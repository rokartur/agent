// The servers listening in a session's worktree: the browser's start page lists them, and the workspace's footer offers
// them while the browser tab is closed. ade/host/src/browser.rs finds them from the worktree's processes, never over
// the network, and none for a session on another host.

import { ContextMenuPanel, ContextMenuRoot, ContextMenuTrigger } from "@rokartur/ui/context-menu";
import type { SessionInfo } from "./ipc";
import { usePreviewPorts } from "./preview-ports";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { browserServers } from "./browser-ipc";
import { useTranslation } from "./internationalization";

export function useServers(session: string | undefined, enabled: boolean) {
  const remote = useQueryClient()
    .getQueryData<SessionInfo[]>(["sessions"])
    ?.find((item) => item.id === session)?.remote_host;
  const forwards = usePreviewPorts(remote ? session : undefined, enabled);
  const local = useQuery({
    queryKey: ["browser-servers", session],
    queryFn: () => browserServers(session!),
    enabled: !!session && enabled && !remote,
    staleTime: 5_000,
    refetchInterval: 5_000,
  });
  return remote
    ? {
        ...forwards,
        data: forwards.data?.items.map((item) => ({ port: item.local, command: remote + ":" + item.port })),
      }
    : local;
}

/** The worktree's servers in the workspace's footer, each opening in the browser tab. Nothing while there are none. */
export function ServersStatus({ session, open }: { session?: string; open: (url: string) => void }) {
  const t = useTranslation();
  const { data } = useServers(session, true);
  const servers = data ?? [];
  if (servers.length === 0) return null;
  const items = servers.map(({ port, command }) => ({
    id: String(port),
    label: `${t("Open")} localhost:${port} (${command})`,
    onSelect: () => open(`http://localhost:${port}`),
  }));
  return (
    <footer
      aria-label={t("Worktree status")}
      className="flex h-5 flex-none justify-end border-t border-border-subtle px-3 text-xs"
    >
      <ContextMenuRoot label={t("Local servers in this worktree")} items={items}>
        {/* The trigger is the control itself: a button inside it would be a second stop for the same menu. */}
        <ContextMenuTrigger role="button" className="cursor-default rounded-sm px-1 hover:bg-hover">
          {`:${servers[0]!.port}${servers.length > 1 ? ` +${servers.length - 1}` : ""}`}
        </ContextMenuTrigger>
        <ContextMenuPanel />
      </ContextMenuRoot>
    </footer>
  );
}
