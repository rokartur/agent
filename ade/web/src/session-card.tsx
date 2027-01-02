// A thread's hover card, as T3 Code's `ThreadHoverCard.tsx` and `ThreadStatusIndicators.tsx` at 1f9a4589 draw it.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { useQuery } from "@tanstack/react-query";
import type { ReactElement, ReactNode } from "react";
import { brands } from "./brands";
import { cn } from "cn";
import { forgeLinks, type ForgeLink } from "./forge-ipc";
import { HoverCardContent, HoverCardRoot, HoverCardTrigger } from "./hover-card";
import { Brand, Icon } from "./icon";
import { useTranslation } from "./internationalization";
import type { IconName } from "../icons";
import { deviceName, sessionCard, sessionModel, type SessionInfo } from "./ipc";
import { isScratch } from "./navigation";
import { environmentOf } from "./sidebar-model";
import { useSidebarPrefs } from "./sidebar-prefs";
import { agentColor, ProjectMark } from "./sidebar-row";
import { linkState, stacks } from "./thread-links-model";

type Preview = Pick<SessionInfo, "id" | "cwd" | "title" | "project"> & {
  label: string;
  agent: string;
  /** The other computer it works on, whose folders are not here to look at. */
  host: string | null;
  failed?: boolean;
};

export const CARD_DELAY = 600;
export const CARD_CLASS = "w-auto max-w-80 rounded-md!";
const LISTED = 8;

export function SessionCard({ id, cwd, title, project, label, agent, host, failed }: Preview) {
  const t = useTranslation();
  const [prefs, , views] = useSidebarPrefs();
  const device = useQuery({ queryKey: ["device-name"], queryFn: deviceName, staleTime: Infinity, enabled: !host });
  const model = useQuery({ queryKey: ["session-model", id], queryFn: () => sessionModel(id), retry: false, gcTime: 0 });
  const head = useQuery({
    queryKey: ["card-head", cwd],
    queryFn: () => sessionCard(cwd, true),
    enabled: !host,
    retry: false,
    refetchInterval: 2500,
    gcTime: 0,
  });
  const forge = useQuery({ queryKey: ["forge-links", id], queryFn: () => forgeLinks(id), staleTime: 30_000 });
  const view = views?.sessions.find((session) => session.id === id);
  const terminals = Number(view?.sidebar.terminalCount ?? 0);
  const scratch = isScratch({ project });
  const branch = head.data?.branch;
  return (
    <div data-card={id} className="flex min-w-0 flex-col gap-2 text-xs/4 font-normal">
      <p className="truncate text-xs/[15px] font-medium">{title || t("New thread")}</p>
      <div className="flex flex-col gap-1.5 pl-0.5">
        <Fact
          name="project"
          mark={<ProjectMark label={label} icon={prefs.projectIcons[project]} scratch={scratch} className="size-3!" />}
        >
          {label}
        </Fact>
        <Fact name="computer" mark={<Mark name={host ? "hard-drive" : "laptop"} />}>
          {host ?? device.data ?? t("This device")}
        </Fact>
        {!host && branch && (
          <Fact name="branch" mark={<Mark name="git-branch" />}>
            {branch}
          </Fact>
        )}
        {!host && !scratch && cwd !== project && (
          <Fact name="worktree" mark={<Mark name="folder" />}>
            {cwd.split(/[\\/]/).filter(Boolean).at(-1)}
          </Fact>
        )}
        <Fact
          name="model"
          mark={
            <span className="flex shrink-0" style={{ color: agentColor(view?.sidebar.agentAccent) }}>
              <Brand name={brands[agent] ? agent : "agent"} className="size-3" />
            </span>
          }
        >
          {model.data ?? agent}
        </Fact>
        {terminals > 0 && (
          <Fact name="terminals" mark={<Mark name="square-terminal" className="text-success" />}>
            {t(terminals === 1 ? "{count} terminal process running" : "{count} terminal processes running", {
              count: terminals,
            })}
          </Fact>
        )}
        {failed && (
          <p data-fact="failed" className="flex min-w-0 items-center gap-2 text-danger">
            <Mark name="circle-alert" />
            <span className="truncate">{t("Error occurred")}</span>
          </p>
        )}
      </div>
      <PullRequests links={forge.data ?? (view?.links ?? []).map(numberOnly)} />
    </div>
  );
}

const numberOnly = ([kind, number]: [string, number]) => ({ kind, number, title: "", state: "", pull: null });

function PullRequests({ links }: { links: Pick<ForgeLink, "kind" | "number" | "title" | "state" | "pull">[] }) {
  const t = useTranslation();
  const all = stacks(links);
  const total = all.flat().length;
  if (!total) return null;
  const listed = all.map((stack, at) => ({
    stack,
    shown: stack.slice(0, Math.max(0, LISTED - all.slice(0, at).flat().length)),
  }));
  return (
    <div className="flex flex-col gap-1.5 border-t border-border/60 pt-2 pl-0.5">
      {listed.map(({ stack, shown }) => {
        const rows = shown.map((link) => <PullRequest key={link.number} link={link} />);
        if (shown.length < 2) return rows;
        return (
          <div
            key={"stack-" + shown[0]!.number}
            data-stack
            className="-mx-[7px] -my-px flex flex-col gap-1.5 rounded-md border border-border/60 px-1.5 py-1"
          >
            <p className="flex min-w-0 items-center gap-2 text-secondary">
              <Mark name="layers" />
              <span className="shrink-0 text-foreground">{t("Stack")}</span>
              <span className="truncate">{t("{count} pull requests", { count: stack.length })}</span>
            </p>
            {rows}
          </div>
        );
      })}
      {total > LISTED && <p className="px-1 text-secondary">{t("+{count} more", { count: total - LISTED })}</p>}
    </div>
  );
}

function PullRequest({ link }: { link: Pick<ForgeLink, "number" | "title" | "state" | "pull"> }) {
  const state = linkState(link);
  return (
    <p data-pull-request={link.number} className="flex min-w-0 items-center gap-2 text-secondary">
      <Mark name={state.icon} className={state.tone} />
      <span className="shrink-0 font-mono tabular-nums">#{link.number}</span>
      <span className="truncate text-foreground/75">{link.title}</span>
    </p>
  );
}

function Mark({ name, className }: { name: IconName; className?: string }) {
  return <Icon name={name} className={cn("size-3 shrink-0", className)} />;
}

function Fact({ name, mark, children }: { name: string; mark: ReactNode; children: ReactNode }) {
  return (
    <p data-fact={name} className="flex min-w-0 items-center gap-2 text-secondary">
      {mark}
      <span className="truncate text-foreground/75">{children}</span>
    </p>
  );
}

export function SessionHover({ session, children }: { session?: SessionInfo; children: ReactElement }) {
  if (!session) return children;
  return (
    <HoverCardRoot openDelay={CARD_DELAY}>
      <HoverCardTrigger>{children}</HoverCardTrigger>
      <HoverCardContent className={CARD_CLASS}>
        <SessionCard
          id={session.id}
          cwd={session.cwd}
          title={session.title}
          project={session.project}
          label={session.project.split(/[\\/]/).filter(Boolean).at(-1) || session.folder}
          agent={session.command[0]?.split("/").at(-1) ?? "agent"}
          host={session.remote_host ?? environmentOf(session.command)}
        />
      </HoverCardContent>
    </HoverCardRoot>
  );
}
