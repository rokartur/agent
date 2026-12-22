import { HoverCardContent, HoverCardRoot, HoverCardTrigger } from "@rokartur/ui/hover-card";
import { useQuery } from "@tanstack/react-query";
import type { ReactElement } from "react";
import { sessionCard, sessionReply, type SessionInfo, type Status } from "./ipc";
import { StatusGlyph } from "./sidebar-row";

type Preview = Pick<SessionInfo, "id" | "cwd" | "title" | "project"> & { status?: Status; remote: boolean };

export function SessionCard({ id, cwd, title, project, status, remote }: Preview) {
  const reply = useQuery({ queryKey: ["session-reply", id], queryFn: () => sessionReply(id), retry: false, gcTime: 0 });
  // Only mounted cards observe HEAD. Never poll gh or reuse another branch's checks.
  const head = useQuery({
    queryKey: ["card-head", cwd],
    queryFn: () => sessionCard(cwd, true),
    enabled: !remote,
    retry: false,
    refetchInterval: 2500,
    gcTime: 0,
  });
  const branch = remote ? null : head.data?.branch;
  const pr = useQuery({
    queryKey: ["card", cwd, branch],
    queryFn: () => sessionCard(cwd),
    enabled: !!branch,
    staleTime: 30_000,
    retry: false,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
  return (
    <div data-card={id} className="flex w-72 flex-col gap-1 text-sm">
      <p className="flex items-center gap-1 font-medium">
        {status && <StatusGlyph status={status} />}
        <span className="truncate">{title || "New session"}</span>
      </p>
      <p className="truncate text-xs text-secondary">{[project, branch].filter(Boolean).join(" / ")}</p>
      {pr.data?.pr != null && pr.data.branch === branch && (
        <p className="text-xs text-secondary">
          #{pr.data.pr}: {pr.data.checks}
        </p>
      )}
      {reply.data && (
        <p className="line-clamp-4 break-words text-xs text-secondary">{reply.data.replaceAll("`", "")}</p>
      )}
    </div>
  );
}

export function SessionHover({ session, children }: { session?: SessionInfo; children: ReactElement }) {
  if (!session) return children;
  const project = session.project.split(/[\\/]/).filter(Boolean).at(-1) || session.folder;
  return (
    <HoverCardRoot openDelay={500}>
      <HoverCardTrigger>{children}</HoverCardTrigger>
      <HoverCardContent>
        <SessionCard
          id={session.id}
          cwd={session.cwd}
          title={session.title}
          project={project}
          remote={!!session.remote_host || !!session.remote_cwd}
        />
      </HoverCardContent>
    </HoverCardRoot>
  );
}
