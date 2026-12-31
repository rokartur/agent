import { SessionHover } from "./session-card";
// Thread titles share the sidebar's actions, including their permission checks and confirmation dialogs.
import { useQueryClient } from "@tanstack/react-query";
import { useRef, useState, type MouseEvent, type ReactNode, type RefObject } from "react";
import { flushSync } from "react-dom";
import { notify } from "./add-project-toasts";
import { Icon, ToolbarGlyph } from "./icon";
import { useTranslation } from "./internationalization";
import { renameSession, type SessionInfo } from "./ipc";
import { isScratch } from "./navigation";
import type { HeaderActions, HeaderExtras } from "./sidebar";

type Props = {
  session: SessionInfo;
  inline: boolean;
  menu: RefObject<HeaderActions | null>;
  actions: Omit<HeaderExtras, "rename">;
  create: () => void;
  children: ReactNode;
};

/** The header is keyed by session ID. An asynchronous rename can finish after the user has left the conversation. */
export function ThreadHeading({ session, menu, inline, create, actions, children }: Props) {
  const t = useTranslation();
  const client = useQueryClient();
  const button = useRef<HTMLButtonElement>(null);
  const [editing, setEditing] = useState<{ value: string; original: string } | null>(null);
  const [saving, setSaving] = useState(false);
  const closing = useRef(false);
  const scratch = isScratch(session);
  const name = session.title || t("New thread");
  const draft = !session.title;
  const crumbs = scratch ? [t("No project")] : breadcrumb(session);
  const rename = () => {
    if (saving || draft) return;
    closing.current = false;
    setEditing({ value: name, original: name });
  };
  const open = (anchor: { x: number; y: number }, via: "title" | "context") => {
    if (editing) return;
    if (menu.current?.open(session.id, anchor, { ...actions, rename }, via)) return;
    if (!draft) notify({ type: "warning", title: "Thread actions are unavailable. Reopen this thread and try again." });
  };
  const doubleClick = (event: MouseEvent) => {
    if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
    if (event.target instanceof Element && event.target.closest("[data-thread-title-chevron]")) return;
    menu.current?.close();
    rename();
  };
  const save = async (value: string, original: string) => {
    const title = value.trim();
    if (!title) {
      notify({ type: "warning", title: t("Thread title cannot be empty") });
      return;
    }
    if (title === original) return;
    setSaving(true);
    try {
      await renameSession(session.id, title, session);
      await Promise.all(["sessions", "sidebar"].map((key) => client.invalidateQueries({ queryKey: [key] })));
    } catch (error) {
      notify({ type: "error", title: t("Failed to rename thread"), description: String(error) });
      // Keep the text for another attempt even when the file system refused the write.
      closing.current = false;
      setEditing({ value, original });
    } finally {
      setSaving(false);
    }
  };
  const finish = (commit: boolean, returnFocus: boolean) => {
    if (!editing || closing.current) return;
    closing.current = true;
    if (returnFocus) {
      flushSync(() => setEditing(null));
      button.current?.focus({ preventScroll: true });
    } else {
      setEditing(null);
    }
    if (commit) void save(editing.value, editing.original);
  };
  const title = (
    <SessionHover session={session}>
      <h2 className="min-w-[1ch] truncate" dir="auto">
        {name}
      </h2>
    </SessionHover>
  );
  return (
    <div
      className="thread-heading"
      data-tauri-drag-region="deep"
      onContextMenu={(event) => {
        if (editing || (draft && scratch)) return;
        event.preventDefault();
        open({ x: event.clientX, y: event.clientY }, "context");
      }}
    >
      <nav title={session.cwd} aria-label={t("Breadcrumb")} className="window-crumbs">
        <button
          type="button"
          className="inline-flex min-w-0 items-center gap-1.5"
          aria-label={t("New thread in {project}", { project: crumbs[0] })}
          onClick={create}
        >
          <ToolbarGlyph name={scratch ? "message-square-dashed" : "folder"} className="size-3.5" />
          <span className="truncate">{crumbs[0]}</span>
        </button>
        {crumbs.slice(1).map((crumb, index) => (
          <span key={index} className="truncate">
            / {crumb}
          </span>
        ))}
        <span aria-hidden>/</span>
      </nav>
      <div className={editing ? "min-w-28 flex-1" : "flex min-w-0 items-center"} data-tab={inline ? "chat" : undefined}>
        {editing ? (
          <input
            autoFocus
            dir="auto"
            aria-label={t("Thread title")}
            className="min-w-0 w-full rounded-sm bg-transparent text-sm font-medium outline-none ring-1 ring-inset ring-ring/50 focus:ring-ring"
            value={editing.value}
            onChange={(event) => setEditing({ ...editing, value: event.currentTarget.value })}
            onFocus={(event) => event.currentTarget.select()}
            onBlur={(event) =>
              finish(!(event.relatedTarget instanceof Element && event.relatedTarget.closest("button")), false)
            }
            onKeyDown={(event) => {
              if (event.nativeEvent.isComposing || event.keyCode === 229) return;
              if (event.key !== "Escape" && event.key !== "Enter") return;
              event.preventDefault();
              event.stopPropagation();
              finish(event.key === "Enter", true);
            }}
          />
        ) : draft ? (
          title
        ) : (
          <button
            type="button"
            ref={button}
            className="thread-title-button"
            aria-label={t("Thread actions for {title}", { title: name })}
            aria-haspopup="menu"
            aria-busy={saving || undefined}
            onClick={(event) => {
              if (event.detail >= 2) return;
              const bounds = event.currentTarget.getBoundingClientRect();
              open({ x: bounds.left, y: bounds.bottom + 4 }, "title");
            }}
            onDoubleClick={doubleClick}
          >
            {title}
            <span data-thread-title-chevron aria-hidden>
              <Icon name="chevron-down" className="size-3.5" />
            </span>
          </button>
        )}
      </div>
      {!editing && <div className="min-w-2 flex-1 self-stretch" />}
      <div className="title-tools">{children}</div>
    </div>
  );
}

function breadcrumb(session: SessionInfo) {
  const name = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
  const crumbs = [name(session.project)];
  if (session.cwd !== session.project) crumbs.push(name(session.cwd));
  if (session.branch) crumbs.push(session.branch);
  return crumbs;
}
