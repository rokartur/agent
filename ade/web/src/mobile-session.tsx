// A session on the paired device: the desktop's own conversation view (TabContent → ThreadView, Composer) with what
// only a phone needs around it: Back, the messages waiting to go out (MOB-02, T3's queued messages above the
// composer), a draft that met a newer one on the computer, and the session's widgets.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useToastStack } from "@rokartur/ui/toast-stack";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import type { DiffRequest } from "./diff-request";
import { Icon } from "./icon";
import { sessions, sidebar, type SessionInfo } from "./ipc";
import { useFiling } from "./mobile-filing";
import { FilingActions, PendingBadge, RenameDialog, homeView, rowsOf, STATUS_LABELS, useHomeView } from "./mobile-home";
import { isOfflinePath, offlineName, type Queued } from "./mobile-offline";
import { back, go, useScreen } from "./mobile-routes";
import { runtime, useFilings, useIsPrivate, useKnown, useLocalDraft, useOutbox, useStaleAt } from "./mobile-runtime";
import { canOperate, canReadChanges, offers, PRIVATE_ATTACHMENTS, TERMINAL } from "./mobile-transport";
import { StaleNote, copyText } from "./mobile-ui";
import { TabContent } from "./tab-content";

/** Commands the desktop's window answers; here they belong to Agent on the computer. */
const DESKTOP_COMMANDS = new Set([
  "/resume",
  "/attach",
  "/env",
  "/move",
  "/voice settings",
  "/wrapped",
  "/login",
  "/logout",
  "/quit",
  "/exit",
]);

export function SessionScreen({
  id,
  wide,
  openDiff,
}: {
  id: string;
  wide: boolean;
  openDiff: (request: DiffRequest) => void;
}) {
  const screen = useScreen();
  const { toast } = useToastStack();
  const known = useKnown();
  const host = known?.host.id;
  const list = useQuery({ queryKey: ["sessions"], queryFn: sessions });
  const view = useHomeView();
  const listing = useQuery({ queryKey: ["sidebar", view], queryFn: () => sidebar(homeView(view)) });
  const row = rowsOf(listing.data).find((each) => each.id === id);
  const info: SessionInfo | undefined =
    list.data?.find((each) => each.id === id) ??
    (row && {
      id,
      title: row.title,
      project: row.project,
      cwd: row.cwd,
      folder: row.cwd,
      branch: null,
      pristine: false,
      command: [],
    });
  const stale = useStaleAt("session_records", { id });
  const outbox = useOutbox(host, id);
  const draft = useLocalDraft(host, id);
  const [menu, setMenu] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const secret = useIsPrivate(id);
  const title = info?.title || "New thread";
  const hasTerminal = !!known?.client.scopes.includes(TERMINAL) && offers(known, "terminal_open");
  const hasChanges = canReadChanges(known);

  const file = useFiling();
  const pending = useFilings(host).some((filing) => filing.session === id);
  // A list filtered on Home may leave the session out; it keeps its section then.
  const filable = row ?? { id, title, section: "active" as const, archived: false };
  const archive = async () => {
    if (await file(filable, { archived: true }, "Archived")) go({ name: "home" });
  };

  return (
    <section className="m-screen m-session" aria-label={title}>
      <div className="m-screen-head">
        {!wide && (
          <button type="button" className="m-icon-button" aria-label="Back" onClick={() => back(screen)}>
            <Icon name="arrow-left" />
          </button>
        )}
        <div className="m-session-title">
          <h1 className="m-title">{title}</h1>
          {row && (
            <span className="m-row-meta">
              {row.project_label} · {STATUS_LABELS[row.status]}
            </span>
          )}
          {pending && <PendingBadge />}
        </div>
        {wide && hasChanges && <PanelButton id={id} panel="changes" icon="file-diff" label="Changes" />}
        {wide && hasTerminal && <PanelButton id={id} panel="terminal" icon="square-terminal" label="Terminal" />}
        <button
          type="button"
          className="m-icon-button"
          aria-label="Thread actions"
          aria-haspopup="dialog"
          onClick={() => setMenu(true)}
        >
          <Icon name="ellipsis-vertical" />
        </button>
      </div>
      {secret && (
        <div className="m-banner" data-tone="info" role="note" data-testid="private-session">
          <Icon name="eye-off" />
          <span className="m-banner-text">
            <strong>Private thread.</strong> Nothing of it is kept on this device: it cannot be read offline, a message
            cannot wait for the connection
            {known?.host.features?.includes(PRIVATE_ATTACHMENTS)
              ? ", and attachments stay only in the computer's memory."
              : ", and attachments are off."}
          </span>
        </div>
      )}
      <StaleNote at={stale} what="this conversation" />
      {draft?.conflict && <DraftConflict session={id} text={draft.text} problem={draft.conflict} />}
      {outbox.length > 0 && <Outbox items={outbox} />}
      <div className="m-thread">
        {info ? (
          <TabContent
            tab={{ kind: "chat" }}
            session={info}
            openSession={(next) => go({ name: "session", id: next })}
            openDiff={hasChanges ? openDiff : undefined}
            providers={() =>
              toast({
                type: "info",
                title: "Providers are set up on the computer",
                description: "Open Agent → Settings → Providers there.",
              })
            }
            windowAction={(command) => {
              if (command === "/stats") {
                go({ name: "usage" });
                return true;
              }
              if (!DESKTOP_COMMANDS.has(command)) return false;
              toast({ type: "info", title: `${command} runs in Agent on the computer` });
              return true;
            }}
          />
        ) : list.isPending || listing.isPending ? (
          <p role="status" className="m-loading">
            Opening the thread…
          </p>
        ) : (
          <p role="alert" className="m-error">
            {list.isError ? String(list.error) : "This thread is not on the computer any more."}
          </p>
        )}
      </div>
      <Dialog open={menu} onOpenChange={setMenu}>
        <DialogPopup className="m-sheet">
          <DialogHeader title={title} description={info?.folder} />
          <DialogBody>
            <div className="m-sheet-actions">
              <MenuAction
                disabled={!hasChanges}
                icon="file-diff"
                label="Changes"
                run={() => go({ name: "changes", id })}
                close={setMenu}
              />
              <MenuAction
                disabled={!hasTerminal}
                icon="square-terminal"
                label="Terminal"
                run={() => go({ name: "terminal", id })}
                close={setMenu}
              />
              <MenuAction
                icon="git-pull-request"
                label="Pull requests"
                run={() => go({ name: "prs", project: info?.project ?? null })}
                close={setMenu}
              />
              <MenuAction
                disabled={!canOperate(known, "rename_session")}
                icon="pencil"
                label="Rename"
                run={() => setRenaming(true)}
                close={setMenu}
              />
              <MenuAction
                icon="copy"
                label="Copy thread reference"
                run={() =>
                  void copyText(`ade://session/${id}`).then((copied) =>
                    toast({
                      type: copied ? "success" : "warning",
                      title: copied ? "Copied" : "Copying is not allowed here",
                    }),
                  )
                }
                close={setMenu}
              />
              {row && <FilingActions row={row} file={file} close={setMenu} />}
              <MenuAction
                disabled={!canOperate(known, "file_sessions")}
                icon="archive"
                label="Archive"
                run={() => void archive()}
                close={setMenu}
              />
            </div>
          </DialogBody>
        </DialogPopup>
      </Dialog>
      {renaming && <RenameDialog id={id} title={info?.title ?? ""} close={() => setRenaming(false)} />}
    </section>
  );
}

/** Opens what stands beside the session on a wide screen, or closes it. */
function PanelButton({
  id,
  panel,
  icon,
  label,
}: {
  id: string;
  panel: "changes" | "terminal";
  icon: Parameters<typeof Icon>[0]["name"];
  label: string;
}) {
  const { name } = useScreen();
  const shown = name === panel;
  return (
    <button
      type="button"
      className="m-icon-button"
      aria-label={label}
      title={label}
      aria-pressed={shown}
      onClick={() => go({ name: shown ? "session" : panel, id }, name !== "session")}
    >
      <Icon name={icon} />
    </button>
  );
}

function MenuAction({
  disabled,
  icon,
  label,
  run,
  close,
}: {
  disabled?: boolean;
  icon: Parameters<typeof Icon>[0]["name"];
  label: string;
  run: () => void;
  close: (open: boolean) => void;
}) {
  return (
    <button
      type="button"
      className="m-sheet-action"
      disabled={disabled}
      onClick={() => {
        close(false);
        run();
      }}
    >
      <Icon name={icon} />
      <span>{label}</span>
    </button>
  );
}

const STATES: Record<Queued["state"], { label: string; tone: "neutral" | "info" | "danger" }> = {
  waiting: { label: "Waiting", tone: "neutral" },
  sending: { label: "Sending", tone: "info" },
  failed: { label: "Not sent", tone: "danger" },
};

/** The session's messages written without a connection: they go out in order once the computer answers. */
export function Outbox({ items }: { items: Queued[] }) {
  const { offline, ipc } = runtime();
  const [editing, setEditing] = useState<Queued | null>(null);
  return (
    <section className="m-outbox" aria-label="Messages waiting to send">
      <h2 className="m-outbox-title">
        <Icon name="send" />
        {items.length} message{items.length === 1 ? "" : "s"} waiting to send
      </h2>
      <ol className="m-outbox-list">
        {items.map((item) => (
          <li key={item.key} className="m-outbox-item" data-state={item.state}>
            <p className="m-outbox-text">{item.text || "(attachments only)"}</p>
            {item.attachments.length > 0 && (
              <p className="m-outbox-files">
                <Icon name="paperclip" />
                {item.attachments
                  .map((path) => (isOfflinePath(path) ? offlineName(path) : path.split("/").pop()))
                  .join(", ")}
              </p>
            )}
            <div className="m-outbox-row">
              <Badge tone={STATES[item.state].tone} size="sm">
                {STATES[item.state].label}
              </Badge>
              {item.problem && <span className="m-outbox-problem">{item.problem}</span>}
              <span className="m-outbox-actions">
                {item.state === "failed" && (
                  <Button
                    size="sm"
                    variant="secondary"
                    onClick={() =>
                      void offline.update({ ...item, state: "waiting", problem: "" }).then(() => ipc.flush())
                    }
                  >
                    Retry
                  </Button>
                )}
                {item.state !== "sending" && (
                  <Button size="sm" variant="ghost" onClick={() => setEditing(item)}>
                    Edit
                  </Button>
                )}
                {item.state !== "sending" && (
                  <Button size="sm" variant="ghost" onClick={() => void offline.remove(item.key)}>
                    Delete
                  </Button>
                )}
              </span>
            </div>
          </li>
        ))}
      </ol>
      {editing && <EditQueued item={editing} close={() => setEditing(null)} />}
    </section>
  );
}

function EditQueued({ item, close }: { item: Queued; close: () => void }) {
  const { offline } = runtime();
  const [text, setText] = useState(item.text);
  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogPopup className="m-sheet">
        <DialogHeader title="Edit waiting message" />
        <DialogBody>
          <form
            className="m-form"
            onSubmit={(event) => {
              event.preventDefault();
              void offline.update({ ...item, text, state: "waiting", problem: "" }).then(close);
            }}
          >
            <label className="m-field">
              <span>Message</span>
              <textarea
                className="m-textarea"
                value={text}
                rows={5}
                onChange={(event) => setText(event.currentTarget.value)}
              />
            </label>
            <div className="m-form-actions">
              <Button type="button" variant="ghost" onClick={close}>
                Cancel
              </Button>
              <Button type="submit" variant="primary" disabled={!text.trim() && !item.attachments.length}>
                Save
              </Button>
            </div>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** A draft written offline that the computer refused: its draft changed meanwhile. The user picks which stays. */
function DraftConflict({ session, text, problem }: { session: string; text: string; problem: string }) {
  const { ipc } = runtime();
  const client = useQueryClient();
  const { toast } = useToastStack();
  const resolve = async (keepMine: boolean) => {
    try {
      await ipc.resolveConflict(session, keepMine);
      await client.invalidateQueries({ queryKey: ["records", session] });
    } catch (error) {
      toast({ type: "error", title: "Could not save the draft", description: String(error) });
    }
  };
  return (
    <div className="m-banner" data-tone="warning" role="alert">
      <Icon name="triangle-alert" />
      <div className="m-banner-text">
        <strong>The draft changed on the computer while this device was offline.</strong> {problem}
        <details>
          <summary>Your offline draft</summary>
          <p className="m-pre">{text || "(empty)"}</p>
        </details>
      </div>
      <div className="m-banner-actions">
        <Button size="sm" variant="secondary" onClick={() => void resolve(true)}>
          Keep mine
        </Button>
        <Button size="sm" variant="ghost" onClick={() => void resolve(false)}>
          Use the computer's
        </Button>
      </div>
    </div>
  );
}
