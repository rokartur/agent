import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { searchSessions, type SessionInfo, type Row } from "./ipc";
import {
  linkedHostsView,
  LINKED_HOSTS_QUERY,
  linkedHostsRecords,
  linkedHostsSessions,
  linkedRecordsQuery,
} from "./linked-hosts-ipc";
import { readTranscript, readSessions } from "./linked-hosts-model";
import { phrase, sessionItem, type Entry } from "./palette-model";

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

export function useSessionSearch(
  query: string,
  sessions: SessionInfo[],
  rows: Map<string, Row>,
  openSession: (id: string) => void,
) {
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
    local: Map<string, string>;
    remote: Entry[];
    error: boolean;
  }>();
  useEffect(() => {
    if (!needle) {
      setResult(undefined);
      return;
    }
    let stopped = false;
    const timer = setTimeout(() => {
      const local = new Map<string, string>(),
        remote: Entry[] = [];
      let error = false;
      const update = () => {
        if (!stopped) setResult({ query, hosts: hosts.data, local: new Map(local), remote: [...remote], error });
      };
      void searchSessions(needle)
        .then(
          (hits) => {
            for (const hit of hits) local.set(hit.id, hit.line);
          },
          () => {
            error = true;
          },
        )
        .finally(update);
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
              const entry = sessionItem(session, query, session.folder, undefined, link);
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
                const entry = line && sessionItem(session, query, session.folder, line.text, link);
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
        const item = sessionItem(
          session,
          query,
          rows.get(session.id)?.project_label ?? session.folder,
          current?.local.get(session.id),
        );
        return item ? [{ ...item, session, select: () => openSession(session.id) }] : [];
      })
    : [];
  return { matches: [...matches, ...(current?.remote ?? [])], error: current?.error };
}
