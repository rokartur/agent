// A tab in a window of its own. Closing the window gives the tab back to the main window (`pop_out` in window.rs).
import { Button } from "@rokartur/ui/button";
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import { useDesktopEvent } from "./desktop-ipc";
import { DesktopPopout } from "./desktop-shell";
import { title } from "./dock";
import { flushDrafts } from "./drafts";
import { flushEditorDrafts } from "./editor-drafts";
import { useCommandHotkeys } from "./hotkeys";
import { COMMANDS } from "./keys";
import { sessions, type Tab } from "./ipc";
import { TabContent } from "./tab-content";

export function PopOut({ tab, owner }: { tab: Tab; owner: string | null }) {
  const list = useQuery({ queryKey: ["sessions"], queryFn: sessions });
  const id = tab.kind === "lane" ? tab.session : owner;
  const session = list.data?.find((candidate) => candidate.id === id);
  const content = useRef<HTMLElement>(null);
  const [problem, setProblem] = useState("");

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
  useCommandHotkeys(() => void returnTab(true), {
    skip: COMMANDS.filter(
      (command) => command.id !== "ade::PopOutTab" || (tab.kind !== "chat" && tab.kind !== "lane"),
    ).map((command) => command.id),
  });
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
          {tab.kind === "lane" ? (session?.title ?? "Lane") : title(tab)}
        </span>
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
        ) : (
          <TabContent tab={tab} session={session} />
        )}
      </div>
    </main>
  );
}
