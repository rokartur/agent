import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { listen } from "@tauri-apps/api/event";
import { BrowserTab, type BrowserRequest } from "./browser-tab";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Composer, type ComposerHandle } from "./composer";
import { DiffTab } from "./diff-tab";
import { FilesTab, type OpenFile } from "./files-tab";
import {
  fileSessions,
  chooseSessionFolder,
  folderMissing,
  markSeen,
  openLink,
  copyThread,
  setupToAsk,
  type SetupAsk,
  rewindSession,
  sessionRecords,
  showThread,
  warmSession,
  type SessionInfo,
  type SessionRecord,
  type Tab,
} from "./ipc";
import { onRecords, recordsReady } from "./live";
import { foldLive, openRequest, storedThread, type LiveThread } from "./thread";
import { TerminalView } from "./terminal-view";
import { ThreadView } from "./thread-view";

type Props = {
  visible?: boolean;
  tab: Tab;
  session: SessionInfo | undefined;
  covered?: boolean;
  browserRequest?: BrowserRequest;
  openSession?: (id: string) => void;
  openFile?: OpenFile;
};

export function TabContent({
  visible = true,
  tab,
  session,
  openSession,
  openFile,
  covered = false,
  browserRequest,
}: Props) {
  if (tab.kind === "browser") return <BrowserTab session={session?.id} covered={covered} request={browserRequest} />;
  const label =
    tab.kind === "lane" ? `lane-${tab.session}` : tab.kind === "terminal" ? `terminal-${tab.terminal}` : tab.kind;
  if ((tab.kind === "chat" || tab.kind === "lane") && session)
    return (
      <div data-testid={label} data-thread={session.id} className="h-full">
        <SessionThread
          key={session.id}
          id={session.id}
          archived={session.archived}
          cwd={session.cwd}
          openSession={openSession}
        />
      </div>
    );
  if (tab.kind === "diff" && session)
    return (
      <div data-testid={label} className="h-full">
        <DiffTab key={session.id} session={session} />
      </div>
    );
  if (tab.kind === "files" && session)
    return (
      <div data-testid={label} className="h-full">
        <FilesTab visible={visible} key={session.id} session={session} request={openFile} />
      </div>
    );
  if (tab.kind === "terminal")
    return (
      <div data-testid={label} className="h-full">
        <TerminalView terminal={tab.terminal} cwd={session?.cwd ?? null} />
      </div>
    );
  return (
    <div data-testid={label} className="flex h-full flex-col gap-1 p-4 text-sm">
      <p className="font-medium">{session?.title ?? (tab.kind === "chat" ? "No session" : "")}</p>
      <p className="text-secondary">{placeholder(tab)}</p>
    </div>
  );
}

/** A stored session's thread, with the records its agent adds while it shows, over its composer. */
function SessionThread({
  id,
  archived,
  cwd,
  openSession,
}: {
  id: string;
  archived: boolean;
  cwd: string;
  openSession?: (id: string) => void;
}) {
  const [setup, setSetup] = useState<{ ask: SetupAsk; turns: number; quote: string | null } | null>(null);
  const [creationError, setCreationError] = useState("");
  const fork = async (turns: number, quote: string | null) => {
    setCreationError("");
    const ask = await setupToAsk(cwd).catch(() => null);
    if (ask) setSetup({ ask, turns, quote });
    else await copyThread(id, turns, quote, false);
  };
  const startFork = (consent: string | null) => {
    if (!setup) return;
    void copyThread(id, setup.turns, setup.quote, false, consent).catch((error) => setCreationError(String(error)));
    setSetup(null);
  };
  const records = useQuery({
    queryKey: ["records", id],
    queryFn: async () => {
      await recordsReady();
      return sessionRecords(id);
    },
  });
  const client = useQueryClient();
  const folder = useQuery({
    queryKey: ["folder-missing", id, cwd],
    queryFn: () => folderMissing(id),
    refetchInterval: 5000,
    enabled: !archived,
  });
  const [choosing, setChoosing] = useState(false);
  const [folderError, setFolderError] = useState("");
  const chooseFolder = async () => {
    setChoosing(true);
    setFolderError("");
    try {
      await chooseSessionFolder(id, cwd);
      await Promise.all(
        ["sessions", "sidebar", "records", "folder-missing"].map((key) =>
          client.invalidateQueries({ queryKey: [key] }),
        ),
      );
    } catch (error) {
      setFolderError(String(error));
    } finally {
      setChoosing(false);
    }
  };
  const remote = !!records.data?.remote_host;
  useEffect(() => {
    if (!remote) return;
    let active = true;
    const refresh = () => client.invalidateQueries({ queryKey: ["records", id] });
    const listening = listen<string>("session-link", ({ payload }) => {
      if (active && payload === id) void refresh();
    });
    // Refresh after subscribing so a link transition during the initial read cannot be lost.
    void listening.then(() => {
      if (active) void refresh();
    });
    return () => {
      active = false;
      void listening.then((stop) => stop());
    };
  }, [client, id, remote]);
  const stored = useMemo<LiveThread>(
    () => ({
      thread: storedThread(records.data?.records ?? [], records.data?.seen ?? null),
      seq: records.data?.records.at(-1)?.seq ?? -1,
      working: records.data?.working ?? false,
    }),
    [records.data],
  );
  const [current, setCurrent] = useState(stored);
  const applied = useRef(records.data);
  const duringRead = useRef<SessionRecord[]>([]);
  useLayoutEffect(() => {
    applied.current = records.data;
    const tail = duringRead.current;
    duringRead.current = [];
    setCurrent(foldLive(stored, tail));
  }, [records.data, stored]);
  useLayoutEffect(() => {
    const key = ["records", id];
    return onRecords(id, (batch) => {
      // A disk snapshot can arrive after newer events. Keep only the batches that overlap a
      // read or arrive between its cache update and React committing that snapshot.
      if (client.getQueryState(key)?.fetchStatus === "fetching" || client.getQueryData(key) !== applied.current)
        duringRead.current.push(...batch);
      setCurrent((previous) => foldLive(previous, batch));
    });
  }, [id, client]);
  useEffect(() => {
    void showThread(id, true).then(() =>
      Promise.all([
        client.invalidateQueries({ queryKey: ["sidebar"] }),
        client.invalidateQueries({ queryKey: ["activity"] }),
      ]),
    );
    return () => {
      void showThread(id, false);
    };
  }, [id, client]);
  // A new session's agent starts now, so its pickers show before the first prompt.
  const shouldWarm = records.data?.records.length === 0 || remote;
  useEffect(() => {
    if (shouldWarm && !archived && folder.data === false) void warmSession(id);
  }, [id, shouldWarm, archived, folder.data]);
  // Leaving the thread marks its last record seen, for the visit line the next time it opens.
  const last = useRef(-1);
  last.current = current.seq;
  useEffect(
    () => () => {
      const seen = last.current;
      if (seen < 0) return;
      // The cached records lack what the agent added meanwhile, so the next visit reads them again.
      void markSeen(id, seen).then(() => client.invalidateQueries({ queryKey: ["records", id] }));
    },
    [id, client],
  );
  const onLink = (url: string) => {
    if (url.startsWith("ade://session/")) openSession?.(url.slice("ade://session/".length));
    else void openLink(id, url);
  };
  const composer = useRef<ComposerHandle>(null);
  const onRewind = async (nth: number) => {
    await rewindSession(id, nth);
    await client.invalidateQueries({ queryKey: ["records", id] });
  };
  const host = records.data?.unreachable ? records.data.remote_host : null;
  const readOnly = archived || !!host || folder.data === true;
  const request = current.working ? openRequest(current.thread.rows) : undefined;
  const fresh =
    !!records.data && !readOnly && !current.working && !records.data.waiting && current.thread.rows.length === 0;
  const said = useAnnouncement(request ? "needs_you" : current.working ? "working" : "idle");
  return (
    <div
      className={fresh ? "mx-auto flex h-full w-full max-w-[760px] flex-col justify-center" : "flex h-full flex-col"}
    >
      {/* Read by VoiceOver, NVDA and Orca as the turn's status changes, without moving focus. */}
      <p role="status" className="sr-only">
        {said}
      </p>
      {fresh ? (
        <h2 className="mb-4 px-4 text-center text-lg font-medium text-foreground">
          {records.data?.project_name
            ? `What should we build in ${records.data.project_name}?`
            : "What should we work on?"}
        </h2>
      ) : (
        <div className="min-h-0 flex-1">
          <ThreadView
            rows={current.thread.rows}
            live={current.working}
            waiting={records.data?.waiting}
            onLink={onLink}
            onFork={readOnly ? undefined : fork}
            onSideChat={readOnly ? undefined : (turns, text) => copyThread(id, turns, text, true)}
            onEditPrompt={readOnly ? undefined : (text) => composer.current?.editPrompt(text)}
            onQuote={readOnly ? undefined : (text, comment) => composer.current?.quoteReply(text, comment)}
            onRewind={readOnly ? undefined : (nth) => void onRewind(nth)}
          />
        </div>
      )}
      {setup && (
        <Dialog open onOpenChange={(open) => !open && setSetup(null)}>
          <DialogPopup>
            <DialogHeader title="Run worktree setup?" description={setup.ask.file} />
            <DialogBody>
              <pre className="overflow-auto whitespace-pre-wrap">{setup.ask.script}</pre>
              <div className="mt-4 flex justify-end gap-3">
                <button onClick={() => startFork(null)}>Skip</button>
                <button onClick={() => startFork(setup.ask.script)}>Run</button>
              </div>
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
      {creationError && <p role="alert">{creationError}</p>}
      {archived ? (
        <div className="mx-4 mb-4 flex items-center justify-between rounded border border-border px-4 py-2 text-sm">
          <span>This session is archived.</span>
          <button
            type="button"
            onClick={async () => {
              await fileSessions([id], null, false);
              await client.invalidateQueries({ queryKey: ["records", id] });
              await Promise.all(
                ["sessions", "sidebar", "activity"].map((key) => client.invalidateQueries({ queryKey: [key] })),
              );
            }}
          >
            Unarchive
          </button>
        </div>
      ) : folder.data ? (
        <div role="alert" className="mx-4 mb-4 rounded border border-border px-4 py-2 text-sm">
          <p className="font-medium">Folder missing</p>
          <p>The folder {cwd} is missing. The agent cannot start there.</p>
          <div className="mt-2 flex gap-3">
            <button type="button" onClick={() => void folder.refetch()}>
              Check again
            </button>
            <button type="button" disabled={choosing} onClick={() => void chooseFolder()}>
              Choose folder
            </button>
          </div>
          {folderError && <p>{folderError}</p>}
        </div>
      ) : host ? (
        <div className="mx-4 mb-4 flex items-center justify-between gap-2 rounded border border-border px-4 py-2 text-sm">
          <span role="status">{host} is unreachable. The thread is read-only until the connection returns.</span>
          <button type="button" onClick={() => void warmSession(id)}>
            Retry connection
          </button>
        </div>
      ) : null}
      {!archived && !host && records.data && (
        <div className={folder.data ? "hidden" : "contents"}>
          <Composer
            ref={composer}
            id={id}
            draft={records.data.draft}
            working={current.working}
            enterSends={records.data.enter_sends}
            config={current.thread.config}
            commands={current.thread.commands}
            agent={records.data.command}
            onAgentSwitched={() => client.invalidateQueries({ queryKey: ["records", id] })}
            usage={current.thread.usage}
            cost={current.thread.cost}
            request={request}
          />
        </div>
      )}
    </div>
  );
}

type TurnStatus = "working" | "needs_you" | "idle";

/** What a screen reader says when the shown session's status turns from `before` to `after`, as the gpui ADE does. */
export function announcement(before: TurnStatus, after: TurnStatus) {
  if (after === before) return null;
  if (after === "working") return "Agent working";
  if (after === "needs_you") return "Agent needs you";
  return before === "working" ? "Agent done" : null;
}

/** The last announcement; it changes only on a change of status worth saying, so the live region speaks once. */
function useAnnouncement(status: TurnStatus) {
  const [said, setSaid] = useState({ status, text: "" });
  if (said.status !== status) setSaid({ status, text: announcement(said.status, status) ?? said.text });
  return said.text;
}

function placeholder(tab: Tab) {
  switch (tab.kind) {
    case "chat":
    case "lane":
      return "No session to show.";
    case "diff":
      return "No session to show.";
    case "files":
      return "No session to show.";
    case "overview":
      return "The overview arrives with the thread actions.";
  }
}
