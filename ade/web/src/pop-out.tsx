// A tab in a window of its own. Closing the window gives the tab back to the main window (`pop_out` in window.rs).
import { Button } from "@rokartur/ui/button";
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef } from "react";
import { notify, NoticeToaster } from "./add-project-toasts";
import { cycleAppearance } from "./appearance-cycle";
import { isMac } from "./browser-keys";
import { useDesktopEvent } from "./desktop-ipc";
import { DesktopPopout } from "./desktop-shell";
import { title } from "./dock";
import { flushDrafts } from "./drafts";
import { flushEditorDrafts } from "./editor-drafts";
import { useCommandHotkeys } from "./hotkeys";
import { COMMANDS } from "./keys";
import { contextReader } from "./keys-context";
import { sessions, type Tab } from "./ipc";
import { useTranslation } from "./internationalization";
import { askMain, type MainRequest } from "./pop-out-requests";
import { readAloud } from "./read-aloud";
import { RenderErrorBoundary } from "./render-error-boundary";
import { TabContent } from "./tab-content";
import { ThreadWindow } from "./thread-window";

export function PopOut({ tab, owner }: { tab: Tab; owner: string | null }) {
  const list = useQuery({ queryKey: ["sessions"], queryFn: sessions });
  const id = tab.kind === "lane" ? tab.session : owner;
  const session = list.data?.find((candidate) => candidate.id === id);
  const content = useRef<HTMLElement>(null);
  const t = useTranslation();
  const ask = (request: MainRequest) =>
    void askMain(request).catch((error) => notify({ type: "error", title: String(error) }));
  const openTerminalWeb = (url: string) => ask({ kind: "browser-tab", url, owner: session?.id });
  const thread = tab.kind === "chat" || tab.kind === "lane";

  // An explicit return follows the tab. Closing the window leaves the main window where it was.
  const returnTab = useCallback(
    async (focus: boolean) => {
      const root = content.current;
      if (!root || root.inert) return;
      // Keep a second close request or a last edit from racing the saved copy.
      root.inert = true;
      try {
        await flushDrafts();
        await flushEditorDrafts();
        await invoke("return_pop_out", { focus });
      } catch (error) {
        root.inert = false;
        notify({
          type: "error",
          title: t("Could not return this tab to the main window."),
          description: String(error),
        });
      }
    },
    [t],
  );
  useCommandHotkeys(
    (command) => (command === "appearance.cycle" ? cycleAppearance(t) : void returnTab(command === "ade::PopOutTab")),
    {
      skip: COMMANDS.map(({ id }) => id).filter(
        (id) => id !== "ade::CloseTab" && id !== "appearance.cycle" && !(thread && id === "ade::PopOutTab"),
      ),
    },
  );
  // The command's own key is left to the shell in a terminal, but Command-W closes a window of macOS whatever is in it.
  // A thread's window has terminals of its own, which that key closes first.
  useEffect(() => {
    if (!isMac()) return;
    const close = (event: KeyboardEvent) => {
      if (event.key !== "w" || !event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
      if (thread && contextReader()("terminalFocus")) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      void returnTab(false);
    };
    window.addEventListener("keydown", close, true);
    return () => window.removeEventListener("keydown", close, true);
  }, [returnTab, thread]);
  useDesktopEvent<{ session: string }>("return_pop_out", (request) => {
    if (thread && request.session === id) void returnTab(true);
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

  if (thread && session)
    return (
      <main ref={content} className="workspace flex h-dvh min-h-0 overflow-clip bg-background text-foreground">
        <DesktopPopout />
        <RenderErrorBoundary resetKey={session.id}>
          <ThreadWindow key={session.id} tab={tab} session={session} ask={ask} />
        </RenderErrorBoundary>
        <NoticeToaster />
      </main>
    );
  return (
    <main ref={content} className="flex h-screen flex-col bg-background text-foreground">
      <DesktopPopout />
      <header
        data-tauri-drag-region="deep"
        className="flex h-(--title-height) flex-none items-center gap-2 pr-[calc(12px+var(--window-caption))] pl-(--window-inset) text-sm"
      >
        <span data-window-title className="min-w-0 flex-1 truncate">
          {title(tab, t)}
        </span>
        <Button size="sm" variant="ghost" onClick={() => void returnTab(true)}>
          {t("Return to main window")}
        </Button>
      </header>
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
              ? t("Opening thread…")
              : t("This thread is unavailable. Close this window and reopen the thread from the sidebar.")}
          </p>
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
