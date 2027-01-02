import { Button } from "@rokartur/ui/button";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { ArchiveEntryPreview, ArchiveRows } from "./file-archive";
import { diskSource, DISK_IMAGE_REQUEST_LIMIT } from "./file-disk-source";
import type { DiskCommand, DiskMessage } from "./file-disk.worker";
import { previewRead, type PreviewStat } from "./file-preview-ipc";
import { msg, useTranslation } from "./internationalization";

const UNREADABLE = msg("Could not read the disk image. Check the file or open it in another app.");
const messages: Record<string, string> = {
  "disk-image-encrypted": msg("This disk image is encrypted. Open it in its original app."),
  "disk-image-apfs": msg("APFS disk image previews are unavailable. Only HFS+ volumes are supported."),
  "disk-image-compression-unsupported": msg("This disk image uses unsupported compression."),
  "disk-image-entry-compressed": msg("The selected file uses unsupported compression."),
  "disk-image-too-large": msg("This disk image exceeds the preview limits."),
  "disk-image-too-many-entries": msg("This disk image contains too many entries."),
  "archive-metadata-too-large": msg("The disk image catalog is too large to preview."),
  "archive-empty": msg("This disk image is empty."),
  "archive-entry-too-large": msg("This file is over 16 MiB. Select a smaller file."),
  "archive-entry-unavailable": msg("This entry is unavailable."),
  "disk-image-unsupported": msg("This image does not contain a supported HFS+ volume."),
  "file-unavailable": msg("The disk image changed or became unavailable. Reopen the file to try again."),
};

type State = { name: string; bytes?: Uint8Array; error?: string };

export default function DiskImageView({ session, stat, hex }: { session: string; stat: PreviewStat; hex: ReactNode }) {
  const t = useTranslation();
  const [listing, setListing] = useState<Extract<DiskMessage, { type: "listing" }>>();
  const [error, setError] = useState<string>();
  const [selection, setSelection] = useState<State>();
  const [showHex, setShowHex] = useState(false);
  const select = useRef<(path?: string) => void>(() => {});
  const { path, size } = stat;
  useEffect(() => {
    if (showHex) return;
    let worker: Worker;
    try {
      worker = new Worker(new URL("./file-disk.worker.ts", import.meta.url), { type: "module" });
    } catch {
      setError("Could not start the disk image viewer.");
      return;
    }
    const controller = new AbortController();
    const source = diskSource(size, (offset, length) => previewRead(session, path, offset, length));
    let token = 0;
    let timer: ReturnType<typeof setTimeout>;
    function close() {
      clearTimeout(timer);
      controller.abort();
      worker.terminate();
    }
    function fail(message = UNREADABLE) {
      if (controller.signal.aborted) return;
      close();
      setError(message);
    }
    function send(data: DiskCommand, transfer: ArrayBuffer[] = []) {
      if (controller.signal.aborted) return;
      try {
        worker.postMessage(data, transfer);
      } catch {
        fail();
      }
    }
    function start() {
      clearTimeout(timer);
      timer = setTimeout(() => fail(msg("The disk image took too long to open.")), 20000);
    }
    select.current = (name) => {
      clearTimeout(timer);
      token++;
      if (name === undefined) {
        send({ op: "cancel" });
        setSelection(undefined);
      } else {
        setSelection({ name });
        start();
        send({ op: "open", path: name, token });
      }
    };
    worker.onerror = () => fail();
    worker.onmessageerror = () => fail();
    worker.onmessage = ({ data }: MessageEvent<DiskMessage>) => {
      if (controller.signal.aborted) return;
      if (data.type === "read") {
        // Read only ranges of this tab's file. The worker has no access to IPC or other paths.
        if (data.length > DISK_IMAGE_REQUEST_LIMIT) return fail();
        source.read(data.offset, data.length, controller.signal).then(
          (bytes) => send({ op: "data", id: data.id, bytes }, [bytes.buffer]),
          () => fail(messages["file-unavailable"]),
        );
        return;
      }
      if ("token" in data && data.token !== undefined && data.token !== token) return;
      clearTimeout(timer);
      if (data.type === "listing") setListing(data);
      else if (data.type === "entry") setSelection((old) => old && { name: old.name, bytes: data.bytes });
      else {
        const problem = messages[data.code] ?? UNREADABLE;
        if (data.token === undefined) fail(problem);
        else setSelection((old) => old && { name: old.name, error: problem });
      }
    };
    start();
    send({ op: "list", size });
    return close;
  }, [session, path, size, showHex]);

  if (showHex) return hex;
  if (error)
    return (
      <div className="p-4 text-sm">
        <p role="alert" className="text-danger">
          {t(error)}
        </p>
        <Button className="mt-2" size="sm" variant="secondary" type="button" onClick={() => setShowHex(true)}>
          {t("Show bytes")}
        </Button>
      </div>
    );
  if (!listing)
    return (
      <p role="status" className="p-4 text-sm text-secondary">
        {t("Opening disk image…")}
      </p>
    );
  return (
    <ArchiveRows
      stat={stat}
      volume={listing.volume}
      entries={listing.entries}
      open={(path) => select.current(path)}
      showBytes={() => setShowHex(true)}
      selected={selection?.name}
      back={() => select.current()}
    >
      {selection &&
        (selection.error ? (
          <p role="alert" className="p-4 text-sm text-danger">
            {t(selection.error)}
          </p>
        ) : selection.bytes ? (
          <ArchiveEntryPreview name={selection.name} bytes={selection.bytes} />
        ) : (
          <p role="status" className="p-4 text-sm text-secondary">
            {t("Opening file…")}
          </p>
        ))}
    </ArchiveRows>
  );
}
