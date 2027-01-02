import type { Action } from "./worktrees";
import { useQuery } from "@tanstack/react-query";
import { ContextMenuPanel, ContextMenuRoot, ContextMenuRow } from "@rokartur/ui/context-menu";
import { ScrollArea } from "@rokartur/ui/scroll-area";
import { lazy, Suspense, useEffect, useLayoutEffect, useRef, useState } from "react";
import { ContextTarget } from "./context-target";
import { focusTab } from "./dock";
import type { SideThreadOpenTarget } from "./side-chat-model";

const Lineage = lazy(async () => ({ default: (await import("./side-chat-list")).Lineage }));
const SideChats = lazy(async () => ({ default: (await import("./side-chat-list")).SideChats }));
const ThreadLinks = lazy(async () => ({ default: (await import("./thread-links")).ThreadLinks }));
import { isScratch } from "./navigation";
import { OpenInPicker } from "./external-editor";
import { items as labels, useDetailsItems, type Item } from "./thread-details-prefs";
import { DetailsBlocks } from "./thread-details-blocks";
import { DetailsBranch } from "./thread-details-branch";
import { hiddenAt, useDensity } from "./thread-details-density";
import { DetailsServers, DetailsAutomations, DetailsTasks, DetailsContext, DetailsPace } from "./thread-details-info";
import { DetailsScripts } from "./thread-details-scripts";
import { Glyph, ROW, SPLIT_CHEVRON, SPLIT_PRIMARY, SplitRow } from "./thread-details-section";
import type { LinkOpener } from "./thread-links";
import { ThreadChanges } from "./thread-changes";
import { ThreadLoad } from "./thread-load";
import { ThreadLimits } from "./thread-limits";
import { Icon, ToolbarGlyph } from "./icon";
import { useTranslation } from "./internationalization";
import { titled } from "./key-title";
import { useKeys } from "./keys";
import { deviceName, type SessionInfo } from "./ipc";

const GitActions = lazy(async () => ({ default: (await import("./forge-git-actions")).ForgeGitActions }));

type Props = {
  openBrowser?: (url: string) => void;
  workspaceControls?: React.ReactNode;
  /** Starts a session on another machine. */
  chooseHost?: () => void;
  actions?: Action[];
  runAction: (action: Action) => void;
  session: SessionInfo;
  inline: boolean;
  close: () => void;
  overview: () => void;
  changes: () => void;
  /** Opens the editor of one project script, or of a new one. */
  editScript: (id?: string) => void;
  showRelated?: (session: string, target: SideThreadOpenTarget) => void;
  panelAvailable?: boolean;
  openUsage?: () => void;
  /** "Other repositories", for a session that can take in more of them. */
  repositories?: React.ReactNode;
  /** Shows a linked pull request or issue in the app. */
  openLink?: LinkOpener;
  /** Puts a task for the agent in the composer. */
  handOff?: (text: string) => void;
  openSubagent?: (call: string) => void;
  openSubagents?: () => void;
  openAutomations?: () => void;
};

export function ThreadDetails({
  openBrowser,
  workspaceControls,
  chooseHost,
  actions,
  runAction,
  session,
  inline,
  close,
  overview,
  changes,
  editScript,
  showRelated,
  panelAvailable = false,
  openUsage,
  repositories,
  openLink,
  handOff,
  openSubagent,
  openSubagents,
  openAutomations,
}: Props) {
  const t = useTranslation();
  const keys = useKeys();
  const host = session.command.indexOf("--on");
  const remote = host >= 0;
  const name = useQuery({ queryKey: ["device-name"], queryFn: deviceName, staleTime: Infinity, enabled: !remote });
  const card = useRef<HTMLElement | null>(null);
  const manual = useRef(!inline);
  useEffect(() => {
    if (manual.current) card.current?.querySelector<HTMLElement>("[data-details-block] button")?.focus();
  }, []);
  const prefs = useDetailsItems();
  const content = useRef<HTMLDivElement>(null);
  const density = useDensity(card, content, session.id + ":" + prefs.order.filter(prefs.visible).join(","));
  const shown = prefs.order.filter(
    (item) => item === "gitActions" || (prefs.visible(item) && !hiddenAt(density, item)),
  );
  const machine = (
    <>
      {remote ? <ToolbarGlyph name="server" className="size-4" /> : <Glyph name="laptop" className="text-muted" />}
      <span className="truncate">{remote ? session.command[host + 1] : name.data || t("This device")}</span>
    </>
  );
  const render = (item: Item) => {
    switch (item) {
      case "environment":
        return chooseHost ? (
          <SplitRow
            end={
              <button
                type="button"
                className={SPLIT_CHEVRON}
                aria-label={t("Run on")}
                title={titled(t("Start a thread on another environment"), keys.get("ade::EnvironmentPicker"))}
                onClick={chooseHost}
              >
                <Icon name="chevron-down" className="size-4" />
              </button>
            }
          >
            <button type="button" className={SPLIT_PRIMARY} onClick={overview} title={session.cwd}>
              {machine}
            </button>
          </SplitRow>
        ) : (
          <button type="button" className={ROW} onClick={overview} title={session.cwd}>
            {machine}
          </button>
        );
      case "workspace":
        return !remote && workspaceControls;
      case "openIn":
        return (!remote || session.remote_cwd) && <OpenInPicker session={session.id} remote={remote} />;
      case "scripts":
        return (
          !remote &&
          session.project && (
            <DetailsScripts
              key={session.project}
              project={session.project}
              actions={actions ?? []}
              run={runAction}
              edit={editScript}
            />
          )
        );
      case "branch":
        return (
          (session.branch || !remote) && (
            <>
              {session.branch && !remote && session.project && (
                <DetailsBranch key={session.id} session={session} branch={session.branch} />
              )}
              {session.branch && (remote || !session.project) && (
                <button type="button" className={ROW} onClick={overview}>
                  <Icon name="git-branch" className="text-muted" />
                  <span className="truncate">
                    {session.branch}
                    {remote && session.pull_requests?.length ? " · " + session.pull_requests.join(", ") : ""}
                  </span>
                </button>
              )}
              {!remote && (
                <Suspense fallback={null}>
                  <ThreadLinks session={session.id} open={openLink} handOff={handOff} />
                </Suspense>
              )}
            </>
          )
        );
      case "gitActions":
        return (
          !remote &&
          !isScratch(session) && (
            <Suspense fallback={null}>
              <GitActions
                key={session.id}
                session={session.id}
                folder={session.cwd.split(/[\\/]/).findLast(Boolean) ?? session.cwd}
                visible={prefs.visible("gitActions")}
              />
            </Suspense>
          )
        );
      case "repositories":
        return !remote && repositories;
      case "changes":
        return !remote && !isScratch(session) && <ThreadChanges session={session.id} open={changes} />;
      case "servers":
        return !remote && !isScratch(session) && <DetailsServers id={session.id} open={openBrowser} />;
      case "automations":
        return !remote && !session.private && <DetailsAutomations session={session} manage={openAutomations} />;
      case "lineage":
        return (
          showRelated &&
          !session.private && (
            <Suspense fallback={null}>
              <Lineage
                session={session.id}
                panelAvailable={panelAvailable}
                onOpen={showRelated}
                openSubagent={openSubagent}
                openPanel={openSubagents}
              />
            </Suspense>
          )
        );
      case "sideChats":
        return (
          showRelated &&
          !session.private && (
            <Suspense fallback={null}>
              <SideChats session={session.id} panelAvailable={panelAvailable} onOpen={showRelated} />
            </Suspense>
          )
        );
      case "tasks":
        return <DetailsTasks id={session.id} compact={density !== "full"} />;
      case "usage":
        return <ThreadLimits session={session.id} openUsage={openUsage} />;
      case "context":
        return <DetailsContext id={session.id} />;
      case "pace":
        return <DetailsPace id={session.id} />;
      case "machineLoad":
        return !remote && <ThreadLoad />;
    }
  };
  const [empty, setEmpty] = useState(false);
  useLayoutEffect(() => {
    const element = content.current;
    if (!element) return;
    // Rows come from many queries, so what shows is read off the page: a card of empty blocks offers its menu.
    const look = () => setEmpty(!element.querySelector("[data-details-block] > :not(:empty)"));
    look();
    const observer = new MutationObserver(look);
    observer.observe(element, { childList: true, subtree: true });
    return () => observer.disconnect();
  }, []);
  const menu = prefs.ready
    ? [
        ...prefs.order.map((item) => ({
          id: item as string,
          label: t(labels[item]),
          checked: prefs.visible(item),
          icon: prefs.visible(item) ? <Icon name="check" className="size-4 text-foreground" /> : <></>,
          onSelect: () => prefs.toggle(item),
        })),
        { id: "reset", label: t("Reset to default"), icon: <></>, disabled: prefs.isDefault, onSelect: prefs.reset },
      ]
    : [];
  return (
    <ContextMenuRoot label={t("Show in thread details")} items={menu}>
      <ContextTarget>
        {({ "aria-haspopup": _popup, "aria-expanded": _expanded, ref: target, ...menuTarget }) => (
          <section
            {...menuTarget}
            ref={(node) => {
              card.current = node;
              if (target && typeof target === "object") target.current = node as HTMLDivElement | null;
            }}
            aria-label={t("Thread details")}
            className="thread-details"
            data-inline={inline}
            data-density={density}
            onKeyDown={(event) => {
              if (event.key === "Escape" && !event.defaultPrevented) {
                event.stopPropagation();
                event.preventDefault();
                close();
                focusTab("chat");
              }
            }}
          >
            <ScrollArea className="max-h-full" fade={24}>
              <div ref={content}>
                <DetailsBlocks order={prefs.order} shown={shown} render={render} reorder={prefs.reorder} />
                {empty && prefs.ready && (
                  <div className="thread-details-group">
                    <button
                      type="button"
                      className={ROW}
                      onClick={(event) => {
                        const at = event.currentTarget.getBoundingClientRect();
                        event.currentTarget.dispatchEvent(
                          new MouseEvent("contextmenu", {
                            bubbles: true,
                            cancelable: true,
                            clientX: at.left,
                            clientY: at.bottom,
                          }),
                        );
                      }}
                    >
                      <Icon name="settings-2" className="text-muted" />
                      {t("Choose what to show")}
                    </button>
                  </div>
                )}
                {remote && (
                  <p className="px-4.5 pb-2 text-xs text-secondary">
                    {t("Open this folder on its host to edit local files.")}
                  </p>
                )}
              </div>
            </ScrollArea>
          </section>
        )}
      </ContextTarget>
      <ContextMenuPanel
        className="max-h-[80vh] overflow-y-auto"
        renderItem={(item, index) => (
          <>
            {index === 0 && (
              <p role="presentation" className="px-2.5 pt-1.5 pb-1 text-xs font-medium text-muted">
                {t("Show in thread details")}
              </p>
            )}
            {item.id === "reset" && <hr className="-mx-1 my-1 border-t border-border-subtle" />}
            <ContextMenuRow item={item} index={index} />
          </>
        )}
      />
    </ContextMenuRoot>
  );
}
