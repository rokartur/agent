import { useQuery } from "@tanstack/react-query";
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { focusTab } from "./dock";
import type { SideThreadOpenTarget } from "./side-chat-model";

const SideChatList = lazy(async () => ({ default: (await import("./side-chat-list")).SideChatList }));
import { isScratch } from "./navigation";
import { OpenInPicker, openWith } from "./external-editor";
import { ToolbarGlyph } from "./icon";
import { deviceName, type SessionInfo } from "./ipc";

const GitActions = lazy(async () => ({ default: (await import("./forge-git-actions")).ForgeGitActions }));

type Props = {
  workspaceControls?: React.ReactNode;
  session: SessionInfo;
  inline: boolean;
  close: () => void;
  overview: () => void;
  editScript: () => void;
  showRelated?: (session: string, target: SideThreadOpenTarget) => void;
  panelAvailable?: boolean;
};

export function ThreadDetails({
  workspaceControls,
  session,
  inline,
  close,
  overview,
  editScript,
  showRelated,
  panelAvailable = false,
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
  return (
    <section
      aria-label="Thread details"
      className="thread-details"
      data-inline={inline}
      onKeyDown={(event) => {
        if (event.key === "Escape" && !event.defaultPrevented) {
          event.stopPropagation();
          event.preventDefault();
          close();
          focusTab("chat");
        }
      }}
    >
      <div className="thread-location">
        <button
          ref={first}
          type="button"
          className="thread-action min-w-0 flex-1"
          onClick={overview}
          title={session.cwd}
        >
          <ToolbarGlyph name={remote ? "server" : "rectangle-ellipsis"} className="size-4" />
          <span className="truncate">{remote ? session.command[host + 1] : name.data || "This device"}</span>
        </button>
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
      </div>
      {!remote && (
        <>
          {workspaceControls}
          <OpenInPicker session={session.id} />
          {!isScratch(session) && (
            <Suspense fallback={null}>
              <GitActions session={session.id} />
            </Suspense>
          )}
          <button className="thread-action w-full" type="button" onClick={editScript}>
            <ToolbarGlyph name="plus" className="size-4" />
            Add project script
          </button>
        </>
      )}
      {remote && session.remote_cwd && <OpenInPicker session={session.id} remote />}
      {remote && <p className="px-2 py-1 text-xs text-secondary">Open this folder on its host to edit local files.</p>}
      {showRelated && !session.private && (
        <Suspense fallback={null}>
          <SideChatList session={session.id} panelAvailable={panelAvailable} onOpen={showRelated} />
        </Suspense>
      )}
      {problem && (
        <p role="alert" className="px-2 py-1 text-danger">
          {problem}
        </p>
      )}
    </section>
  );
}
