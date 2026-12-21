// Files and text from another app (MOB-03): the system's share sheet, for the app installed from the browser
// (mobile-sw.js keeps what was shared), and files dropped on the app from another one beside it in split screen.
// The person picks the session; the files join its composer as attachments and the text its draft.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useToastStack } from "@rokartur/ui/toast-stack";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { attachToComposer } from "./composer-attachments";
import { Icon } from "./icon";
import { saveDraft, sessionRecords, sidebar } from "./ipc";
import { homeView, rowsOf, useHomeView } from "./mobile-home";
import { go, useScreen } from "./mobile-routes";
import { runtime } from "./mobile-runtime";
import { PRIVATE_ATTACHMENTS } from "./mobile-transport";

export const SHARE_CACHE = "agent-mobile-share";

export type Shared = { title: string; text: string; url: string; files: File[] };

type Meta = { title?: string; text?: string; url?: string; files?: { key: string; name: string; type: string }[] };

/** What the service worker kept from the share sheet, then forgets it. */
export async function takeShared(): Promise<Shared | null> {
  if (typeof caches === "undefined") return null;
  const cache = await caches.open(SHARE_CACHE);
  const meta = await cache.match("/mobile-share/meta");
  if (!meta) return null;
  const data = (await meta.json()) as Meta;
  const files: File[] = [];
  for (const file of data.files ?? []) {
    const body = await cache.match(file.key);
    if (body) files.push(new File([await body.blob()], file.name, { type: file.type }));
  }
  for (const request of await cache.keys()) await cache.delete(request);
  return { title: data.title ?? "", text: data.text ?? "", url: data.url ?? "", files };
}

/** The text a share brings, as one block for the draft. */
export function sharedText(shared: Pick<Shared, "title" | "text" | "url">) {
  return [shared.title, shared.text, shared.url]
    .map((part) => part.trim())
    .filter((part, index, all) => part && all.indexOf(part) === index)
    .join("\n");
}

export function ShareInbox() {
  const [shared, setShared] = useState<Shared | null>(null);
  const screen = useScreen();
  useEffect(() => {
    let active = true;
    const read = () =>
      void takeShared().then(
        (next) => active && next && (next.files.length || sharedText(next)) && setShared(next),
        () => {},
      );
    read();
    navigator.serviceWorker?.addEventListener("message", read);
    return () => {
      active = false;
      navigator.serviceWorker?.removeEventListener("message", read);
    };
  }, []);
  // A file dropped where no composer takes it: the session list, a settings page.
  useEffect(() => {
    if (screen.name === "session") return;
    const over = (event: DragEvent) => {
      if (event.dataTransfer?.types.includes("Files")) event.preventDefault();
    };
    const drop = (event: DragEvent) => {
      const files = [...(event.dataTransfer?.files ?? [])];
      if (!files.length) return;
      event.preventDefault();
      setShared({ title: "", text: "", url: "", files });
    };
    window.addEventListener("dragover", over);
    window.addEventListener("drop", drop);
    return () => {
      window.removeEventListener("dragover", over);
      window.removeEventListener("drop", drop);
    };
  }, [screen.name]);
  if (!shared) return null;
  return <SharePicker shared={shared} close={() => setShared(null)} />;
}

function SharePicker({ shared, close }: { shared: Shared; close: () => void }) {
  const view = useHomeView();
  const { toast } = useToastStack();
  const listing = useQuery({ queryKey: ["sidebar", view], queryFn: () => sidebar(homeView(view)) });
  const { ipc, transport } = runtime();
  // A private session takes a file only from a computer that keeps it in memory; otherwise only text.
  const filesOff = shared.files.length > 0 && !transport.known?.host.features?.includes(PRIVATE_ATTACHMENTS);
  const rows = rowsOf(listing.data).filter((row) => !row.archived && !(filesOff && ipc.isPrivate(row.id)));
  const text = sharedText(shared);
  const [busy, setBusy] = useState(false);
  const send = async (id: string) => {
    setBusy(true);
    try {
      if (text) {
        const transcript = await sessionRecords(id);
        const draft = transcript.draft ? `${transcript.draft}\n\n${text}` : text;
        await saveDraft(id, draft, transcript.draft_attachments, transcript.draft, transcript.draft_attachments);
      }
      attachToComposer(id, shared.files);
      close();
      go({ name: "session", id });
    } catch (error) {
      toast({ type: "error", title: "Could not add it to the session", description: String(error) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogPopup className="m-sheet">
        <DialogHeader
          title="Add to a session"
          description={[
            shared.files.length ? `${shared.files.length} file${shared.files.length === 1 ? "" : "s"}` : "",
            text ? "text" : "",
          ]
            .filter(Boolean)
            .join(" and ")}
        />
        <DialogBody>
          {shared.files.length > 0 && (
            <ul className="m-share-files">
              {shared.files.map((file, index) => (
                <li key={index}>
                  <Icon name="paperclip" />
                  {file.name}
                </li>
              ))}
            </ul>
          )}
          {text && <p className="m-pre m-share-text">{text}</p>}
          <ul className="m-share-sessions" aria-label="Sessions">
            {rows.map((row) => (
              <li key={row.id}>
                <button type="button" disabled={busy} onClick={() => void send(row.id)}>
                  <span className="m-row-title">{row.title || "New session"}</span>
                  <span className="m-row-meta">{row.project_label}</span>
                </button>
              </li>
            ))}
          </ul>
          {listing.isSuccess && !rows.length && <p className="m-hint">No session to add it to. Start one first.</p>}
          <div className="m-form-actions">
            <Button variant="ghost" onClick={close}>
              Cancel
            </Button>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
