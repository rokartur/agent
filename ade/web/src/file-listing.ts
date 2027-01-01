import { skipToken, useQuery, type QueryClient, type QueryKey } from "@tanstack/react-query";
import { coalesceRefresh } from "./diff-request";
import { remoteWorkspace, type PreviewStat } from "./file-preview-ipc";
import { sessionListing, type SessionInfo } from "./ipc";

/** Reads the queries under `queryKey` again, one read at a time. A call during a read gets another one after it. */
export function refresher(client: QueryClient, queryKey: QueryKey) {
  return coalesceRefresh(async () => {
    // TanStack answers with the first read while it still runs, and that one began before this call.
    const reads = client.getQueryCache().findAll({ queryKey, fetchStatus: "fetching" });
    await Promise.allSettled(reads.map((query) => query.promise));
    await client.invalidateQueries({ queryKey });
  }).request;
}

/** What an open file's viewer reads again for. An event may be about another file, and reading this one again would
 *  blank its text, reset playback or ask for the PDF password again. A file that cannot be read tries at each event. */
export const fileVersion = (stat: { isError: boolean; data?: Pick<PreviewStat, "changed_ms"> }, event: number) =>
  stat.isError ? event : (stat.data?.changed_ms ?? event);

// The file picker and explorer observe the same query. In particular a hidden
// picker must not reinstate retries on a missing workspace, leaving stale
// entries clickable while the explorer waits for an error.
export function useSessionListing(session: SessionInfo | undefined, visible: boolean) {
  const remote = !!session?.remote_host || !!session?.remote_cwd;
  const cwd = remote ? (session?.remote_cwd ?? "") : (session?.cwd ?? "");
  const listing = useQuery({
    queryKey: remote ? ["remote-listing", session?.id, session?.remote_host, cwd] : ["listing", session?.id, cwd],
    queryFn: session ? async () => (remote ? remoteWorkspace(session.id) : sessionListing(session.id)) : skipToken,
    enabled: visible && !!session,
    retry: false,
    ...(remote && { gcTime: 0, refetchOnWindowFocus: false }),
  });
  return { listing, remote, cwd };
}
