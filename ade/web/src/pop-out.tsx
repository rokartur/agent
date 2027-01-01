// A tab in a window of its own. Closing the window gives the tab back to the main window (`pop_out` in window.rs).
import { Button } from "@rokartur/ui/button";
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useCallback, useEffect, useRef, useState } from "react";
import { NoticeToaster } from "./add-project-toasts";
import { isMac } from "./browser-keys";
import { useBrowserPreferences } from "./browser-prefs";
import { useDesktopEvent } from "./desktop-ipc";
import { DesktopPopout } from "./desktop-shell";
import { focusTab, title } from "./dock";
import { flushDrafts } from "./drafts";
import { flushEditorDrafts } from "./editor-drafts";
import { useCommandHotkeys } from "./hotkeys";
import { isModelCommand, runModelCommand } from "./model-picker";
import { COMMANDS } from "./keys";
import { sessions, type Tab } from "./ipc";
import { useTranslation } from "./internationalization";
import { PopOutDialogs, type PopOutDialog } from "./pop-out-dialogs";
import { askMain, isWindowCommand, type MainRequest } from "./pop-out-requests";
import { readAloud } from "./read-aloud";
import { TabContent } from "./tab-content";

import { ThreadDetails } from "./thread-details";
import { ToolbarGlyph } from "./icon";
import type { DiffRequest } from "./diff-request";
import {
  RepositoriesRow,
  WorkspaceControls,
  WorkspaceRow,
  hasLayout,
  localProject,
  requireAccountsHere,
  showsPlace,
} from "./workspace-controls";
import type { Action } from "./worktrees";
import { worktreeActions } from "./worktrees-ipc";

type Panel = "diff" | "files" | "overview";

export function PopOut({ tab, owner }: { tab: Tab; owner: string | null }) {
  const list = useQuery({ queryKey: ["sessions"], queryFn: sessions });
  const id = tab.kind === "lane" ? tab.session : owner;
  const session = list.data?.find((candidate) => candidate.id === id);
  const content = useRef<HTMLElement>(null);
  const [problem, setProblem] = useState("");
  const t = useTranslation();
  const ask = (request: MainRequest) => {
    setProblem("");
    void askMain(request).catch((error) => setProblem(String(error)));
  };
  const openTerminalWeb =
    useBrowserPreferences().openLinksIn === "builtin" ? (url: string) => ask({ kind: "browser-tab", url }) : undefined;

  const thread = tab.kind === "chat" || tab.kind === "lane";
  const [details, setDetails] = useState(false);
  const [dialog, setDialog] = useState<PopOutDialog>();
  const [panel, setPanel] = useState<Panel>();
  const [diff, setDiff] = useState<DiffRequest>();
  const [terminal, setTerminal] = useState<string>();
  const [showTerminal, setShowTerminal] = useState(false);
  const local = thread && localProject(session);
  const scripts = useQuery({
    queryKey: ["worktree-actions", session?.project],
    queryFn: () => worktreeActions(session!.project),
    enabled: local,
    staleTime: 10_000,
  });
  const choose = () => setDialog({ kind: "workspace" });
  const chooseHost = () => setDialog({ kind: "host" });
  const run = (action: Action) => setDialog({ kind: "script", action });
  /** Runs a command of the composer that is the window's; false for any other. */
  const windowCommand = async (command: string) => {
    switch (command) {
      case "/resume":
        setDialog({ kind: "saved", mode: "resume" });
        return true;
      case "/attach":
        setDialog({ kind: "saved", mode: "attach" });
        return true;
      case "/env":
        setDialog({ kind: "host", current: session?.remote_host || "local" });
        return true;
      case "/move":
        setDialog({ kind: "move" });
        return true;
      case "/login":
      case "/logout":
      case "/usagefleet":
        requireAccountsHere(session);
        if (command === "/logout") ask({ kind: "settings", place: "Providers" });
        setDialog({ kind: "account", mode: command });
        return true;
    }
    if (!isWindowCommand(command) || !session) return false;
    await flushDrafts();
    await flushEditorDrafts();
    await askMain({ kind: "command", owner: session.id, command });
    return true;
  };
  // The keyboard starts in the composer, which is there once the records are.
  const opened = useRef(false);
  const takeFocus = () => {
    if (opened.current) return false;
    opened.current = true;
    return true;
  };
  // Waits for the composer, which clears it as it takes it.
  const [insert, setInsert] = useState<{ kind: "text" | "file"; value: string }>();
  const takeInsert = (kind: "text" | "file") =>
    insert?.kind === kind
      ? () => {
          setInsert(undefined);
          return insert.value;
        }
      : undefined;
  useEffect(() => {
    if (!thread || !showTerminal || terminal) return;
    const port = new BroadcastChannel("ade-thread-terminal:" + getCurrentWindow().label);
    const timeout = window.setTimeout(() => {
      setProblem("The main window did not respond. Try opening the terminal again.");
      setShowTerminal(false);
    }, 10000);
    port.onmessage = ({ data }) => {
      if (data.error) {
        setProblem(data.error);
        setShowTerminal(false);
      } else setTerminal(data.terminal);
    };
    port.postMessage("open");
    return () => {
      window.clearTimeout(timeout);
      port.close();
    };
  }, [thread, showTerminal, terminal]);
  const toggleTerminal = () => {
    setProblem("");
    setShowTerminal(!showTerminal);
    if (terminal || showTerminal) requestAnimationFrame(() => focusTab(showTerminal ? "chat" : "terminal:" + terminal));
  };
  const togglePanel = () => setPanel(panel ? undefined : "diff");
  const toggleDetails = () => setDetails(!details);

  // An explicit return follows the tab. Closing the window leaves the main window where it was.
  const returnTab = useCallback(async (focus: boolean) => {
    const root = content.current;
    if (!root || root.inert) return;
    // Keep a second close request or a last edit from racing the saved copy.
    root.inert = true;
    setProblem("");
    try {
      await flushDrafts();
      await flushEditorDrafts();
      await invoke("return_pop_out", { focus });
    } catch (error) {
      root.inert = false;
      setProblem(`Could not return this tab to the main window. ${String(error)}`);
    }
  }, []);
  useCommandHotkeys(
    (command) => {
      if (isModelCommand(command)) return runModelCommand(command, session?.id);
      if (command === "ade::ThreadDetails") toggleDetails();
      else if (command === "ade::TogglePanel") togglePanel();
      else if (command === "terminal::ToggleTerminal") toggleTerminal();
      else if (command === "ade::ReviewChanges") setPanel("diff");
      else if (command === "ade::PopOutTab") void returnTab(true);
      else if (command === "ade::CloseTab") void returnTab(false);
    },
    {
      skip: COMMANDS.filter(
        ({ id }) =>
          id !== "ade::CloseTab" &&
          (!thread ||
            (!isModelCommand(id) &&
              ![
                "ade::PopOutTab",
                "ade::ThreadDetails",
                "ade::TogglePanel",
                "terminal::ToggleTerminal",
                "ade::ReviewChanges",
              ].includes(id))),
      ).map(({ id }) => id),
    },
  );
  // The command's own key is left to the shell in a terminal, but Command-W closes a window of macOS whatever is in it.
  useEffect(() => {
    if (!isMac()) return;
    const close = (event: KeyboardEvent) => {
      if (event.key !== "w" || !event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      void returnTab(false);
    };
    window.addEventListener("keydown", close, true);
    return () => window.removeEventListener("keydown", close, true);
  }, [returnTab]);
  useDesktopEvent<{ session: string }>("return_pop_out", (request) => {
    if ((tab.kind === "chat" || tab.kind === "lane") && request.session === id) void returnTab(true);
  });
  useEffect(() => {
    // Closing the window waits for nothing here, so pagehide starts the writes that remain.
    const save = () => {
      readAloud().stop();
      void Promise.allSettled([flushDrafts(), flushEditorDrafts()]);
    };
    window.addEventListener("pagehide", save);
    return () => window.removeEventListener("pagehide", save);
  }, []);

  return (
    <main ref={content} className="flex h-screen flex-col bg-background text-foreground">
      <DesktopPopout />
      <header
        data-tauri-drag-region="deep"
        className="flex h-10 flex-none items-center gap-2 border-b border-border-subtle pr-3 pl-(--window-inset) text-sm"
      >
        <span data-window-title className="min-w-0 flex-1 truncate">
          {(thread && session?.title) || title(tab, t)}
        </span>
        {thread && session && (
          <>
            <Button
              size="icon-sm"
              variant="ghost"
              aria-label={t("Toggle terminal")}
              aria-pressed={showTerminal}
              onClick={toggleTerminal}
            >
              <ToolbarGlyph name="square-terminal" className="size-4" />
            </Button>
            <Button
              size="icon-sm"
              variant="ghost"
              aria-label={t("Toggle thread details panel")}
              aria-pressed={details}
              onClick={toggleDetails}
            >
              <ToolbarGlyph name="square-menu" className="size-4" />
            </Button>
            <Button
              size="icon-sm"
              variant="ghost"
              aria-label={t("Toggle right panel")}
              aria-pressed={!!panel}
              onClick={togglePanel}
            >
              <ToolbarGlyph name="panel-right" className="size-4" />
            </Button>
          </>
        )}
        <Button size="sm" variant="ghost" onClick={() => void returnTab(true)}>
          {t("Return to main window")}
        </Button>
      </header>
      {problem && (
        <p role="alert" className="px-3 py-2 text-sm text-danger">
          {problem}
        </p>
      )}
      <div className="min-h-0 flex-1 bg-surface-raised">
        {tab.kind === "browser" ? (
          <div className="flex h-full flex-col items-center justify-center gap-3 p-4 text-sm">
            <p>{t("This browser tab is in the main window")}</p>
            <Button size="sm" variant="secondary" onClick={() => void returnTab(true)}>
              {t("Return to main window to view browser")}
            </Button>
          </div>
        ) : id && !session && tab.kind !== "terminal" ? (
          <p role="status" className="p-4 text-sm">
            {list.isPending
              ? t("Opening session…")
              : t("This session is unavailable. Close this window and reopen the session from the sidebar.")}
          </p>
        ) : thread && session ? (
          <div className="relative flex h-full">
            <div className="flex min-w-0 flex-1 flex-col">
              <div className="min-h-0 flex-1" data-tab-content="chat">
                <TabContent
                  tab={tab}
                  session={session}
                  openDiff={(request) => {
                    setDiff(request);
                    setPanel("diff");
                  }}
                  openSession={(next) => ask({ kind: "session", session: next, lane: tab.kind === "lane" })}
                  showRelated={(next, target) => ask({ kind: "related", session: next, target })}
                  panelAvailable
                  onCloseSide={(side, parent) => ask({ kind: "close-side", session: side, parent })}
                  openSubagent={(asking, call, automatic = false) =>
                    ask({ kind: "subagent", owner: asking, call, automatic })
                  }
                  openInTab={(file, document = false) => ask({ kind: "file", owner: session.id, file, document })}
                  openBrowser={(url) => ask({ kind: "browser", url, remember: false })}
                  providers={() => ask({ kind: "settings", place: "Providers" })}
                  openProjects={() => ask({ kind: "projects" })}
                  mentionProject={(path) => ask({ kind: "project", path })}
                  mentionEnvironment={() => ask({ kind: "settings", place: "Environments" })}
                  mentionSession={({ parent, link }) => ask({ kind: "mention", session: parent, link })}
                  onSendIntent={(intent, next) => {
                    const lane = tab.kind === "lane";
                    if (intent === "next" && next && !lane) ask({ kind: "session", session: next, lane });
                    else if (intent !== "background" || !lane)
                      ask({ kind: "advance", owner: session.id, intent, lane });
                  }}
                  windowAction={windowCommand}
                  workspaceControls={
                    local && (
                      <WorkspaceControls
                        session={session}
                        choose={choose}
                        chooseHost={chooseHost}
                        openServer={(url) => ask({ kind: "browser", url, remember: true })}
                        run={run}
                      />
                    )
                  }
                  takeFocus={takeFocus}
                  takeTerminalContext={takeInsert("text")}
                  takeMention={takeInsert("file")}
                />
              </div>
              {terminal && (
                <div
                  hidden={!showTerminal}
                  className="h-2/5 border-t border-border"
                  data-tab-content={"terminal:" + terminal}
                >
                  <TabContent
                    tab={{ kind: "terminal", terminal }}
                    session={session}
                    openTerminalWeb={openTerminalWeb}
                    addTerminalContext={(value) => setInsert({ kind: "text", value })}
                  />
                </div>
              )}
              {showTerminal && !terminal && <p role="status">{t("Opening terminal…")}</p>}
            </div>
            {panel && (
              <aside
                aria-label={t("Workspace panel")}
                className="flex min-h-0 w-1/2 flex-col border-l border-border bg-background max-sm:absolute max-sm:inset-0 max-sm:w-full"
              >
                <div className="flex gap-1 border-b border-border p-1">
                  {(["diff", "files", "overview"] as const).map((kind) => (
                    <Button
                      key={kind}
                      size="sm"
                      variant="ghost"
                      aria-pressed={panel === kind}
                      onClick={() => setPanel(kind)}
                    >
                      {title({ kind }, t)}
                    </Button>
                  ))}
                </div>
                <div className="min-h-0 flex-1 overflow-auto">
                  <TabContent
                    tab={{ kind: panel }}
                    session={session}
                    diffRequest={diff}
                    onDiffTaken={() => setDiff(undefined)}
                    openSession={(next) => ask({ kind: "session", session: next, lane: false })}
                    openInTab={(file, document = false) => ask({ kind: "file", owner: session.id, file, document })}
                    mentionFile={(value) => setInsert({ kind: "file", value })}
                    onWorktreeRemoved={(repository) => {
                      setPanel(undefined);
                      ask({ kind: "worktree-removed", repository });
                    }}
                  />
                </div>
              </aside>
            )}
            {details && (
              <ThreadDetails
                session={session}
                inline={false}
                close={toggleDetails}
                editScript={() => {
                  setDetails(false);
                  setDialog({ kind: "add-script" });
                }}
                actions={scripts.data?.actions}
                runAction={(action) => {
                  setDetails(false);
                  run(action);
                }}
                workspaceControls={
                  showsPlace(session) && <WorkspaceRow session={session} choose={choose} chooseHost={chooseHost} />
                }
                repositories={hasLayout(session) && <RepositoriesRow session={session} />}
                openBrowser={(url) => ask({ kind: "browser", url, remember: true })}
                showRelated={(next, target) => ask({ kind: "related", session: next, target })}
                panelAvailable
                openUsage={() => ask({ kind: "usage" })}
                openLink={(item, number) => ask({ kind: "linked", owner: session.id, item, number })}
                handOff={(value) => setInsert({ kind: "text", value })}
                openSubagent={(call) => ask({ kind: "subagent", owner: session.id, call, automatic: false })}
                openSubagents={() => ask({ kind: "subagent", owner: session.id, call: null, automatic: false })}
                openAutomations={() => ask({ kind: "settings", place: "Scheduled tasks" })}
                overview={() => {
                  setDetails(false);
                  setPanel("overview");
                }}
                changes={() => {
                  setDetails(false);
                  setPanel("diff");
                }}
              />
            )}
            {dialog && (
              <PopOutDialogs
                dialog={dialog}
                session={session}
                ask={ask}
                onError={setProblem}
                close={() => setDialog(undefined)}
              />
            )}
          </div>
        ) : (
          <TabContent
            tab={tab}
            session={session}
            openTerminalWeb={openTerminalWeb}
            openSession={(next) => ask({ kind: "session", session: next, lane: false })}
            openInTab={
              session && ((file, document = false) => ask({ kind: "file", owner: session.id, file, document }))
            }
            onWorktreeRemoved={(repository) => ask({ kind: "worktree-removed", repository })}
            onFloat={(floating) => floating && ask({ kind: "float-device" })}
            onClose={() => void returnTab(false)}
          />
        )}
      </div>
      <NoticeToaster />
    </main>
  );
}
