import { skipToken, useQuery } from "@tanstack/react-query";
import { remoteWorkspace } from "./file-preview-ipc";
import { sessionListing, type SessionInfo } from "./ipc";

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
