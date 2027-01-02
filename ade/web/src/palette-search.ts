import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { SessionHit } from "./bindings";
import { useTranslation } from "./internationalization";
import { searchSessions, type SessionInfo } from "./ipc";
import {
  linkedHostsView,
  LINKED_HOSTS_QUERY,
  linkedHostsRecords,
  linkedHostsSessions,
  linkedRecordsQuery,
} from "./linked-hosts-ipc";
import { readTranscript, readSessions } from "./linked-hosts-model";
import { matchThread, phrase, threadEntry, type Entry, type Said } from "./palette-model";
import { formatAgo } from "./usage-model";

function remoteSummaries(raw: unknown) {
  const items = (raw as { sessions?: unknown })?.sessions;
  const metadata = new Map<string, Record<string, unknown>>();
  if (Array.isArray(items)) for (const item of items) if (typeof item?.id === "string") metadata.set(item.id, item);
  return readSessions(raw).flatMap((session) => {
    const fields = metadata.get(session.id);
    if (!fields || fields.private || fields.side_parent) return [];
    const text = (key: string) => (typeof fields[key] === "string" ? fields[key] : "");
    const prs = Array.isArray(fields.pull_requests)
      ? fields.pull_requests.filter((v): v is string => typeof v === "string" && /^\d+$/.test(v))
      : [];
    return [{ ...session, project: text("project"), branch: text("branch"), pull_requests: prs }];
  });
}

function matchLinked(
  session: ReturnType<typeof remoteSummaries>[number],
  link: { id: string; label: string },
  query: string,
  message?: Said,
) {
  const place = { project: session.folder, host: link.label, branch: session.branch };
  const entry = { ...threadEntry(session, place, link.id), linked: { environment: link.id, session: session.id } };
  return matchThread(session, entry, query, message);
}

/** The threads that hold `query` in their name, place or messages; `entryOf` is the row of one on this computer. */
export function useSessionSearch(query: string, sessions: SessionInfo[], entryOf: (session: SessionInfo) => Entry) {
  const t = useTranslation();
  const client = useQueryClient();
  const needle = phrase(query);
  const hosts = useQuery({
    queryKey: LINKED_HOSTS_QUERY,
    queryFn: linkedHostsView,
    enabled: !!needle,
    staleTime: 15000,
    retry: false,
  });
  const [result, setResult] = useState<{
    query: string;
    hosts: typeof hosts.data;
    local: Map<string, SessionHit>;
    remote: Entry[];
    /** This computer's messages were read. */
    done: boolean;
    error: boolean;
  }>();
  useEffect(() => {
    if (!needle) {
      setResult(undefined);
      return;
    }
    let stopped = false;
    const timer = setTimeout(() => {
      const local = new Map<string, SessionHit>(),
        remote: Entry[] = [];
      let done = false;
      let error = false;
      const update = () => {
        if (!stopped) setResult({ query, hosts: hosts.data, local: new Map(local), remote: [...remote], done, error });
      };
      void searchSessions(needle)
        .then(
          (hits) => {
            for (const hit of hits) local.set(hit.id, hit);
          },
          () => {
            error = true;
          },
        )
        .finally(() => {
          done = true;
          update();
        });
      // Only the existing read-only calls cross the link. The user's query stays on this computer.
      if (!hosts.data?.enabled || hosts.data.locked) return;
      const links = hosts.data.links.filter((link) => link.status === "reachable" || link.status === "unchecked");
      const scan = async () => {
        while (!stopped && links.length) {
          const link = links.shift()!;
          try {
            const list = await client.fetchQuery({
              queryKey: [
                "linked-hosts",
                "palette-sessions",
                link.id,
                link.created,
                link.access,
                link.pr,
                link.remote_pr,
              ],
              queryFn: () => linkedHostsSessions(link.id),
              staleTime: 10000,
              gcTime: 30000,
              retry: false,
            });
            const pending = remoteSummaries(list).filter((session) => {
              const entry = matchLinked(session, link, query);
              if (entry) remote.push(entry);
              return !entry;
            });
            update();
            for (const session of pending) {
              if (stopped) return;
              try {
                const transcript = await client.fetchQuery({
                  queryKey: linkedRecordsQuery(link.id, session.id),
                  queryFn: async () => readTranscript(await linkedHostsRecords(link.id, session.id, null)),
                  staleTime: 10000,
                  gcTime: 30000,
                  retry: false,
                });
                const line = transcript.lines.find(
                  (line) =>
                    (line.kind === "user" || line.kind === "agent") &&
                    line.text.toLowerCase().includes(needle.toLowerCase()),
                );
                const entry =
                  line && matchLinked(session, link, query, { line: line.text, user: line.kind === "user" });
                if (entry) {
                  remote.push(entry);
                  update();
                }
              } catch {
                error = true;
              }
            }
          } catch {
            error = true;
          }
          update();
        }
      };
      for (let i = 0; i < Math.min(3, links.length); i++) void scan();
    }, 180);
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [client, hosts.data, query, needle]);
  // A disabled, revoked or reconfigured link must lose its matches immediately, even during debounce.
  const current = result?.query === query && result.hosts === hosts.data ? result : null;
  const matches = needle
    ? sessions.flatMap((session) => {
        const hit = current?.local.get(session.id);
        const said = hit && { ...hit, time: hit.at ? formatAgo(hit.at, Date.now(), t) : undefined };
        const found = matchThread(session, entryOf(session), query, said);
        return found ? [found] : [];
      })
    : [];
  return {
    matches: [...matches, ...(current?.remote ?? [])],
    searching: !!needle && !current?.done,
    error: !!current?.error,
  };
}
