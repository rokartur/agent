// A linked computer's sessions, read through the link (HOST-11): the list of that computer's sessions, and one session
// read only, as it goes, with "Connect to interact" for a link with full access. Nothing here sends anything to the
// session: what an agent sends goes through its tools, in its own mode. What the other computer sent is drawn as text.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useState } from "react";
import { useWatchPressure } from "./host-pressure";
import { msg, useTranslation } from "./internationalization";
import { openLink } from "./ipc";
import {
  linkedHostsConnect,
  linkedHostsRecords,
  linkedHostsSessions,
  linkedRecordsQuery,
  useLinkedSessionEvents,
  type LinkView,
  type SessionEvent,
} from "./linked-hosts-ipc";
import {
  mergeLines,
  readSessions,
  readTranscript,
  readUpdates,
  sessionTitle,
  type Line,
  type RemoteSession,
} from "./linked-hosts-model";

export const linkedSessionsQuery = (link: string) => ["linked-hosts", "sessions", link] as const;

/** A linked computer's sessions, newest first as it lists them; one picked opens read only. */
export function LinkedSessions({ link }: { link: Pick<LinkView, "id" | "label" | "access"> }) {
  const t = useTranslation();
  const sessions = useQuery({
    queryKey: linkedSessionsQuery(link.id),
    queryFn: async () => readSessions(await linkedHostsSessions(link.id)),
  });
  const [open, setOpen] = useState<RemoteSession | null>(null);
  useWatchPressure(link.id, sessions.isSuccess && !open);
  if (open) {
    return (
      <div className="grid gap-2">
        <div>
          <Button size="sm" variant="ghost" onClick={() => setOpen(null)}>
            ← {t("All threads on {environment}", { environment: link.label })}
          </Button>
        </div>
        <LinkedSessionPane link={link} session={open.id} title={sessionTitle(open)} />
      </div>
    );
  }
  if (!sessions.data) {
    return (
      <p role={sessions.isError ? "alert" : "status"} className="text-sm text-secondary">
        {sessions.isError ? String(sessions.error) : t("Reading from {environment}…", { environment: link.label })}
      </p>
    );
  }
  if (!sessions.data.length)
    return (
      <p className="text-sm text-secondary">{t("No threads on {environment} yet.", { environment: link.label })}</p>
    );
  return (
    <ul
      aria-label={t("Threads on {environment}", { environment: link.label })}
      className="flex max-h-96 flex-col divide-y divide-border overflow-y-auto rounded-control border border-border"
    >
      {sessions.data.map((session) => (
        <li key={session.id}>
          <button
            type="button"
            className="flex w-full flex-col items-start gap-0.5 px-3 py-2 text-left [--focus-outline-offset:-2px] hover:bg-hover active:bg-surface-pressed"
            onClick={() => setOpen(session)}
          >
            <span className="flex w-full items-center gap-2">
              <span className="min-w-0 flex-1 truncate text-sm font-medium">{sessionTitle(session)}</span>
              {session.started && (
                <Badge tone="info" size="sm">
                  {t("Started from here")}
                </Badge>
              )}
            </span>
            {session.folder && <span className="max-w-full truncate text-xs text-secondary">{session.folder}</span>}
          </button>
        </li>
      ))}
    </ul>
  );
}

/** How connecting this window to that computer went. */
type Connecting = { state: "idle" } | { state: "busy" } | { state: "opened" } | { state: "failed"; reason: string };

/** One session of a linked computer, read only: its prompts, answers, tool calls and turn ends as they come. */
export function LinkedSessionPane({
  link,
  session,
  title,
}: {
  link: Pick<LinkView, "id" | "label" | "access">;
  session: string;
  title: string;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const transcript = useQuery({
    queryKey: linkedRecordsQuery(link.id, session),
    queryFn: async () => readTranscript(await linkedHostsRecords(link.id, session, null)),
  });
  const [stream, setStream] = useState<{ lines: Line[]; working: boolean | null; closed: string }>({
    lines: [],
    working: null,
    closed: "",
  });
  const [connecting, setConnecting] = useState<Connecting>({ state: "idle" });
  const heard = useCallback(
    (event: SessionEvent) => {
      if (event.event === "updates") {
        const more = readUpdates(event.data, session);
        setStream((current) => ({
          ...current,
          lines: mergeLines(current.lines, more.lines),
          working: more.working ?? current.working,
        }));
      } else if (event.event === "closed" || event.event === "bye") {
        setStream((current) => ({
          ...current,
          closed: event.data || t("{environment} stopped sending this thread.", { environment: link.label }),
        }));
      } else if (event.event === "hello") {
        setStream((current) => ({ ...current, closed: "" }));
      }
    },
    [session, link.label, t],
  );
  useWatchPressure(link.id, transcript.isSuccess && !stream.closed);
  useLinkedSessionEvents(link.id, session, heard);
  const lines = mergeLines(transcript.data?.lines ?? [], stream.lines);
  const working = stream.working ?? transcript.data?.working ?? false;
  const connect = async () => {
    setConnecting({ state: "busy" });
    try {
      const connection = await linkedHostsConnect(link.id);
      await openLink("", connection.link);
      setConnecting({ state: "opened" });
    } catch (failure) {
      setConnecting({ state: "failed", reason: String(failure) });
    }
  };
  return (
    <section
      aria-label={t("{thread} on {environment}", { thread: title, environment: link.label })}
      className="flex min-h-0 flex-col gap-2"
    >
      <h3 className="truncate text-sm font-medium">{title}</h3>
      <div
        role="log"
        aria-label={t("Thread on {environment}", { environment: link.label })}
        className="flex max-h-96 min-h-24 flex-col gap-2 overflow-y-auto rounded-control border border-border p-3"
      >
        {transcript.isError ? (
          <p role="alert" className="text-sm text-danger">
            {String(transcript.error)}
          </p>
        ) : !transcript.data ? (
          <p role="status" className="text-sm text-secondary">
            {t("Reading from {environment}…", { environment: link.label })}
          </p>
        ) : lines.length === 0 ? (
          <p className="text-sm text-secondary">{t("Nothing in this thread yet.")}</p>
        ) : (
          lines.map((line) => <TranscriptLine key={line.seq} line={line} />)
        )}
      </div>
      {stream.closed && (
        <p role="status" className="flex flex-wrap items-center gap-2 text-xs text-secondary">
          <span className="min-w-0 flex-1 break-words">
            {t("Not following now: {reason}", { reason: stream.closed })}
          </span>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => {
              setStream({ lines: [], working: null, closed: "" });
              void client.invalidateQueries({ queryKey: linkedRecordsQuery(link.id, session) });
            }}
          >
            {t("Read again")}
          </Button>
        </p>
      )}
      <div className="flex flex-wrap items-center gap-2 rounded-panel border border-border bg-surface-muted px-3 py-2">
        <span className="text-sm font-medium">{t("Read-only")}</span>
        <span role="status" className="min-w-0 flex-1 truncate text-xs text-secondary">
          {t("On|place")} {link.label}
          {working ? ` · ${t("Working")}` : ""}
        </span>
        <Button
          size="sm"
          variant="secondary"
          disabled={link.access !== "full-access" || connecting.state === "busy"}
          title={
            link.access === "full-access"
              ? t("Pairs this computer's browser with that computer, to use its threads there.")
              : t("Only a link with full access connects in one step.")
          }
          onClick={() => void connect()}
        >
          {connecting.state === "busy" ? t("Connecting…") : t("Connect to interact")}
        </Button>
      </div>
      {link.access !== "full-access" && (
        <p className="text-xs text-secondary">
          {t(
            "To work in this thread yourself, pair this device with {environment}: make a pairing link in its Client access settings. Only a link with full access connects in one step.",
            { environment: link.label },
          )}
        </p>
      )}
      {connecting.state === "opened" && (
        <p role="status" className="text-xs text-secondary">
          {t("Opened a one-time pairing link for {environment} in your browser. It works once, for five minutes.", {
            environment: link.label,
          })}
        </p>
      )}
      {connecting.state === "failed" && (
        <p role="alert" className="text-xs break-words text-danger">
          {connecting.reason}
        </p>
      )}
    </section>
  );
}

const SPEAKERS: Record<Line["kind"], string> = {
  user: msg("Prompt"),
  agent: msg("Agent"),
  tool: msg("Tool"),
  turn: msg("Turn ended"),
  error: msg("Error"),
  title: msg("Title"),
  waits: msg("Waiting"),
};

/** One line of a linked session: who, and what, as text. */
export function TranscriptLine({ line }: { line: Line }) {
  const t = useTranslation();
  if (line.kind === "turn") {
    return (
      <p className="border-t border-border pt-1 text-xs text-secondary">
        {t(SPEAKERS.turn)}
        {line.text && line.text !== "end_turn" ? ` (${line.text})` : ""}
      </p>
    );
  }
  return (
    <div className="grid gap-0.5">
      <span className="text-xs font-medium text-secondary">{t(SPEAKERS[line.kind])}</span>
      <p
        className={`text-sm break-words whitespace-pre-wrap ${line.kind === "error" ? "text-danger" : line.kind === "waits" ? "text-warning" : ""}`}
      >
        {line.text}
      </p>
    </div>
  );
}
