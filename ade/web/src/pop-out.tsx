// A tab in a window of its own. Closing the window gives the tab back to the main window (`pop_out` in window.rs).
import { Button } from "@rokartur/ui/button";
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { lazy, Suspense, useCallback, useEffect, useRef, useState } from "react";
import { useDesktopEvent } from "./desktop-ipc";
import { DesktopPopout } from "./desktop-shell";
import { focusTab, title } from "./dock";
import { flushDrafts } from "./drafts";
import { flushEditorDrafts } from "./editor-drafts";
import { useCommandHotkeys } from "./hotkeys";
import { isModelCommand, runModelCommand } from "./model-picker";
import { COMMANDS } from "./keys";
import { sessions, type Tab } from "./ipc";
import { TabContent } from "./tab-content";

import { ThreadDetails } from "./thread-details";
import { ToolbarGlyph } from "./icon";
import type { DiffRequest } from "./diff-request";

const ScriptDialog = lazy(async () => ({ default: (await import("./project-settings")).ProjectScriptDialog }));
type Panel = "diff" | "files" | "overview";

export function PopOut({ tab, owner }: { tab: Tab; owner: string | null }) {
  const list = useQuery({ queryKey: ["sessions"], queryFn: sessions });
  const id = tab.kind === "lane" ? tab.session : owner;
  const session = list.data?.find((candidate) => candidate.id === id);
  const content = useRef<HTMLElement>(null);
  const [problem, setProblem] = useState("");

  const thread = tab.kind === "chat" || tab.kind === "lane";
  const [details, setDetails] = useState(false);
  const [script, setScript] = useState(false);
  const [panel, setPanel] = useState<Panel>();
  const [diff, setDiff] = useState<DiffRequest>();
  const [terminal, setTerminal] = useState<string>();
  const [showTerminal, setShowTerminal] = useState(false);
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
    },
    {
      skip: COMMANDS.filter(
        ({ id }) =>
          !thread ||
          (!isModelCommand(id) &&
            ![
              "ade::PopOutTab",
              "ade::ThreadDetails",
              "ade::TogglePanel",
              "terminal::ToggleTerminal",
              "ade::ReviewChanges",
            ].includes(id)),
      ).map(({ id }) => id),
    },
  );
  useDesktopEvent<{ session: string }>("return_pop_out", (request) => {
    if ((tab.kind === "chat" || tab.kind === "lane") && request.session === id) void returnTab(true);
  });
  useEffect(() => {
    // CEF can dispose of the renderer before a close-request callback gets to
    // run. Never cancel native closure from that renderer. Explicit returns
    // above wait for confirmation, and pagehide starts any remaining writes.
    const save = () => {
      void Promise.allSettled([flushDrafts(), flushEditorDrafts()]);
    };
    window.addEventListener("pagehide", save);
    return () => window.removeEventListener("pagehide", save);
  }, []);

  return (
    <main ref={content} className="flex h-screen flex-col bg-background text-foreground">
      <DesktopPopout />
      <header
        data-tauri-drag-region
        className="flex h-10 flex-none items-center gap-2 border-b border-border-subtle px-3 text-sm"
      >
        <span data-tauri-drag-region className="min-w-0 flex-1 truncate">
          {thread ? session?.title || title(tab) : title(tab)}
        </span>
        {thread && session && (
          <>
            <Button
              size="sm"
              variant="ghost"
              aria-label="Toggle terminal"
              aria-pressed={showTerminal}
              onClick={toggleTerminal}
            >
              <ToolbarGlyph name="square-terminal" className="size-4" />
            </Button>
            <Button
              size="sm"
              variant="ghost"
              aria-label="Toggle thread details panel"
              aria-pressed={details}
              onClick={toggleDetails}
            >
              <ToolbarGlyph name="square-menu" className="size-4" />
            </Button>
            <Button
              size="sm"
              variant="ghost"
              aria-label="Toggle right panel"
              aria-pressed={!!panel}
              onClick={togglePanel}
            >
              <ToolbarGlyph name="panel-right" className="size-4" />
            </Button>
          </>
        )}
        <Button size="sm" variant="ghost" onClick={() => void returnTab(true)}>
          Return to main window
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
            <p>This browser tab is in the main window</p>
            <Button size="sm" variant="secondary" onClick={() => void returnTab(true)}>
              Return to main window to view browser
            </Button>
          </div>
        ) : id && !session && tab.kind !== "terminal" ? (
          <p role="status" className="p-4 text-sm">
            {list.isPending
              ? "Opening session…"
              : "This session is unavailable. Close this window and reopen the session from the sidebar."}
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
                />
              </div>
              {terminal && (
                <div
                  hidden={!showTerminal}
                  className="h-2/5 border-t border-border"
                  data-tab-content={"terminal:" + terminal}
                >
                  <TabContent tab={{ kind: "terminal", terminal }} session={session} />
                </div>
              )}
              {showTerminal && !terminal && <p role="status">Opening terminal…</p>}
            </div>
            {panel && (
              <aside
                aria-label="Workspace panel"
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
                      {title({ kind })}
                    </Button>
                  ))}
                </div>
                <div className="min-h-0 flex-1 overflow-auto">
                  <TabContent
                    tab={{ kind: panel }}
                    session={session}
                    diffRequest={diff}
                    onDiffTaken={() => setDiff(undefined)}
                  />
                </div>
              </aside>
            )}
            {details && (
              <ThreadDetails
                session={session}
                inline={false}
                close={toggleDetails}
                editScript={() => setScript(true)}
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
            {script && (
              <Suspense fallback={<p role="status">Reading project scripts…</p>}>
                <ScriptDialog session={session.id} mode="add" close={() => setScript(false)} />
              </Suspense>
            )}
          </div>
        ) : (
          <TabContent tab={tab} session={session} />
        )}
      </div>
    </main>
  );
}
