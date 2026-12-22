import type { Action } from "./worktrees";
import { useQuery } from "@tanstack/react-query";
import { ContextMenuPanel, ContextMenuRoot } from "@rokartur/ui/context-menu";
import { lazy, Suspense, useEffect, useLayoutEffect, useRef, useState } from "react";
import { ContextTarget } from "./context-target";
import { focusTab } from "./dock";
import type { SideThreadOpenTarget } from "./side-chat-model";

const Lineage = lazy(async () => ({ default: (await import("./side-chat-list")).Lineage }));
const SideChats = lazy(async () => ({ default: (await import("./side-chat-list")).SideChats }));
const ThreadLinks = lazy(async () => ({ default: (await import("./thread-links")).ThreadLinks }));
import { isScratch } from "./navigation";
import { OpenInPicker, openWith } from "./external-editor";
import { DetailsItems } from "./thread-details-items";
import { items as labels, useDetailsItems, type Item } from "./thread-details-prefs";
import { DetailsBlocks } from "./thread-details-blocks";
import { hiddenAt, useDensity } from "./thread-details-density";
import { DetailsServers, DetailsAutomations, DetailsTasks, DetailsContext, DetailsPace } from "./thread-details-info";
import { Glyph } from "./thread-details-section";
import type { LinkOpener } from "./thread-links";
import { ThreadChanges } from "./thread-changes";
import { ThreadLoad } from "./thread-load";
import { ThreadLimits } from "./thread-limits";
import { Icon, ToolbarGlyph } from "./icon";
import { deviceName, type SessionInfo } from "./ipc";

const GitActions = lazy(async () => ({ default: (await import("./forge-git-actions")).ForgeGitActions }));

type Props = {
  openBrowser?: (url: string) => void;
  workspaceControls?: React.ReactNode;
  actions?: Action[];
  runAction?: (action: Action) => void;
  session: SessionInfo;
  inline: boolean;
  close: () => void;
  overview: () => void;
  changes: () => void;
  editScript: () => void;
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
  const host = session.command.indexOf("--on");
  const remote = host >= 0;
  const name = useQuery({ queryKey: ["device-name"], queryFn: deviceName, staleTime: Infinity, enabled: !remote });
  const [problem, setProblem] = useState("");
  const first = useRef<HTMLButtonElement>(null);
  const manual = useRef(!inline);
  useEffect(() => {
    if (manual.current) first.current?.focus();
  }, []);
  const folder = () => {
    setProblem("");
    void openWith({ session: session.id, editor: "file-manager" }).catch((error: unknown) => setProblem(String(error)));
  };
  const prefs = useDetailsItems();
  const card = useRef<HTMLElement | null>(null);
  const content = useRef<HTMLDivElement>(null);
  const density = useDensity(card, content, session.id + ":" + prefs.order.filter(prefs.visible).join(","));
  const tools = (
    <>
      <DetailsItems />
      <button
        type="button"
        className="thread-action"
        aria-label="Close thread details"
        onClick={() => {
          close();
          focusTab("chat");
        }}
      >
        <Icon name="close" className="size-4" />
      </button>
    </>
  );
  const render = (item: Item) => {
    switch (item) {
      case "environment":
        return (
          <div className="thread-location">
            <button
              ref={first}
              type="button"
              className="thread-action min-w-0 flex-1"
              onClick={overview}
              title={session.cwd}
            >
              {remote ? <ToolbarGlyph name="server" /> : <Glyph name="laptop" className="text-muted" />}
              <span className="truncate">{remote ? session.command[host + 1] : name.data || "This device"}</span>
            </button>
            <div className="thread-details-tools">
              {!remote && (
                <button
                  type="button"
                  className="thread-location-folder"
                  onClick={folder}
                  title={session.cwd}
                  aria-label="Open folder"
                >
                  <ToolbarGlyph name="folder" className="size-4" />
                </button>
              )}
              {tools}
            </div>
          </div>
        );
      case "workspace":
        return !remote && workspaceControls;
      case "openIn":
        return (!remote || session.remote_cwd) && <OpenInPicker session={session.id} remote={remote} />;
      case "scripts":
        return (
          !remote && (
            <div className="flex flex-col">
              {actions
                ?.filter((action) => !action.run_on_settle && !action.run_on_worktree_create)
                .map((action) => (
                  <button
                    type="button"
                    key={action.id}
                    className="thread-action w-full"
                    aria-label={"Run project action " + action.name}
                    onClick={() => runAction?.(action)}
                  >
                    <Icon
                      className="size-4"
                      name={
                        action.icon === "debug"
                          ? "square-terminal"
                          : action.icon === "test"
                            ? "circle-check"
                            : action.icon === "configure"
                              ? "settings-2"
                              : action.icon === "lint"
                                ? "search"
                                : action.icon === "build"
                                  ? "building-2"
                                  : "play"
                      }
                    />
                    <span className="truncate">{action.name}</span>
                  </button>
                ))}
              <button className="thread-action w-full" type="button" onClick={editScript}>
                <ToolbarGlyph name="plus" className="size-4" />
                Add project script
              </button>
            </div>
          )
        );
      case "branch":
        return (
          (session.branch || !remote) && (
            <>
              {session.branch && (
                <button type="button" className="thread-action w-full" onClick={overview}>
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
              <GitActions key={session.id} session={session.id} visible={prefs.visible("gitActions")} />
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
  const shown = prefs.order.filter(
    (item) => item === "gitActions" || (prefs.visible(item) && !hiddenAt(density, item)),
  );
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
          label: labels[item],
          checked: prefs.visible(item),
          onSelect: () => prefs.toggle(item),
        })),
        { id: "reset", label: "Reset to default", onSelect: prefs.reset },
      ]
    : [];
  return (
    <ContextMenuRoot label="Show in thread details" items={menu}>
      <ContextTarget>
        {({ "aria-haspopup": _popup, "aria-expanded": _expanded, ref: target, ...menuTarget }) => (
          <section
            {...menuTarget}
            ref={(node) => {
              card.current = node;
              if (target && typeof target === "object") target.current = node as HTMLDivElement | null;
            }}
            aria-label="Thread details"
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
            <div ref={content}>
              {!prefs.visible("environment") && (
                <div className="thread-location thread-location-bare justify-end">{tools}</div>
              )}
              <DetailsBlocks order={prefs.order} shown={shown} render={render} reorder={prefs.reorder} />
              {empty && prefs.ready && (
                <div className="thread-details-group">
                  <button
                    type="button"
                    className="thread-action w-full"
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
                    Choose what to show
                  </button>
                </div>
              )}
              {remote && (
                <p className="px-4.5 pb-2 text-xs text-secondary">Open this folder on its host to edit local files.</p>
              )}
              {problem && (
                <p role="alert" className="px-4.5 pb-2 text-danger">
                  {problem}
                </p>
              )}
            </div>
          </section>
        )}
      </ContextTarget>
      <ContextMenuPanel className="max-h-[80vh] overflow-y-auto" />
    </ContextMenuRoot>
  );
}
