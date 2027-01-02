// The title bar's breadcrumb, after T3 Code's `ChatHeader.tsx` (MIT). Thread titles share the sidebar's actions,
// including their permission checks and confirmation dialogs.
import { useQueryClient } from "@tanstack/react-query";
import { useRef, useState, type MouseEvent, type ReactNode, type RefObject } from "react";
import { flushSync } from "react-dom";
import { notify } from "./add-project-toasts";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { renameSession, type SessionInfo } from "./ipc";
import { isScratch } from "./navigation";
import type { HeaderActions, HeaderExtras } from "./sidebar";
import { useSidebarPrefs } from "./sidebar-prefs";
import { ProjectMark } from "./sidebar-row";
import { useThreadName } from "./thread-name";
import { Tip } from "./tooltip";
import { folderName } from "./welcome-model";

type Props = {
  session: SessionInfo;
  inline: boolean;
  /** The title menu; a thread's own window has none, and its project is a plain label. */
  menu?: { actions: RefObject<HeaderActions | null>; extras: Omit<HeaderExtras, "rename"> };
  create?: () => void;
  /** Opens the thread this one was forked or started from. */
  open: (id: string) => void;
  children: ReactNode;
};

/** The header is keyed by session ID. An asynchronous rename can finish after the user has left the conversation. */
export function ThreadHeading({ session, menu, inline, create, open, children }: Props) {
  const t = useTranslation();
  const client = useQueryClient();
  const button = useRef<HTMLButtonElement>(null);
  const [editing, setEditing] = useState<{ value: string; original: string } | null>(null);
  const [saving, setSaving] = useState(false);
  const closing = useRef(false);
  const [prefs] = useSidebarPrefs();
  const scratch = isScratch(session);
  const name = session.title || t("New thread");
  const draft = !session.title;
  const project = scratch ? t("No project") : folderName(session.project) || session.folder;
  const origin = useOrigin(session);
  const rename = () => {
    if (saving || draft) return;
    closing.current = false;
    setEditing({ value: name, original: name });
  };
  const openMenu = (anchor: { x: number; y: number }, via: "title" | "context") => {
    if (editing || !menu) return;
    if (menu.actions.current?.open(session.id, anchor, { ...menu.extras, rename }, via)) return;
    if (!draft)
      notify({ type: "warning", title: t("Thread actions are unavailable. Reopen this thread and try again.") });
  };
  const doubleClick = (event: MouseEvent) => {
    if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
    if (event.target instanceof Element && event.target.closest("[data-thread-title-chevron]")) return;
    menu?.actions.current?.close();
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
  const projectLabel = (
    <>
      <ProjectMark
        label={project}
        icon={prefs.projectIcons[session.project]}
        scratch={scratch}
        className="window-crumb-mark"
      />
      <span className="truncate">{project}</span>
    </>
  );
  return (
    <div
      className="thread-heading"
      data-tauri-drag-region="deep"
      onContextMenu={(event) => {
        if (editing || (draft && scratch)) return;
        event.preventDefault();
        openMenu({ x: event.clientX, y: event.clientY }, "context");
      }}
    >
      <nav aria-label={t("Thread breadcrumb")} className="window-crumbs">
        <ol>
          <li data-crumb="project">
            {create ? (
              <Tip label={t("New thread in {project}", { project })} side="bottom">
                <button
                  type="button"
                  aria-label={t("New thread in {project}", { project })}
                  data-abandons-rename
                  onClick={create}
                >
                  {projectLabel}
                </button>
              </Tip>
            ) : (
              <Tip label={project} side="bottom">
                <span>{projectLabel}</span>
              </Tip>
            )}
          </li>
          <li aria-hidden>/</li>
          {origin && (
            <>
              <li data-crumb="origin">
                <Tip label={origin.label} side="bottom">
                  {origin.opens ? (
                    <button
                      type="button"
                      aria-label={origin.label}
                      data-abandons-rename
                      onClick={() => open(origin.id)}
                      onContextMenu={(event) => event.stopPropagation()}
                    >
                      <span className="truncate" dir="auto">
                        {origin.title}
                      </span>
                    </button>
                  ) : (
                    <span>
                      <span className="truncate" dir="auto">
                        {origin.title}
                      </span>
                    </span>
                  )}
                </Tip>
              </li>
              <li aria-hidden>/</li>
            </>
          )}
          <li aria-current="page" data-crumb="title" data-tab={inline ? "chat" : undefined}>
            {editing ? (
              <input
                autoFocus
                dir="auto"
                aria-label={t("Thread title")}
                className="min-w-0 w-full rounded-sm bg-transparent text-sm font-medium outline-none ring-1 ring-inset ring-ring/50 focus:ring-ring"
                value={editing.value}
                onChange={(event) => setEditing({ ...editing, value: event.currentTarget.value })}
                onFocus={(event) => event.currentTarget.select()}
                // Leaving by a breadcrumb button abandons an unfinished title; every other blur saves it.
                onBlur={(event) => finish(!event.relatedTarget?.closest("[data-abandons-rename]"), false)}
                onKeyDown={(event) => {
                  if (event.nativeEvent.isComposing || event.keyCode === 229) return;
                  if (event.key !== "Escape" && event.key !== "Enter") return;
                  event.preventDefault();
                  event.stopPropagation();
                  finish(event.key === "Enter", true);
                }}
              />
            ) : draft || !menu ? (
              <Tip label={name} side="bottom">
                <h2 className="min-w-0 truncate" dir="auto" onDoubleClick={doubleClick}>
                  {name}
                </h2>
              </Tip>
            ) : (
              <Tip label={name} side="bottom">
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
                    openMenu({ x: bounds.left, y: bounds.bottom + 4 }, "title");
                  }}
                  onDoubleClick={doubleClick}
                >
                  <h2 className="min-w-0 truncate" dir="auto">
                    {name}
                  </h2>
                  <span data-thread-title-chevron aria-hidden>
                    <Icon name="chevron-down" className="size-3.5" />
                  </span>
                </button>
              </Tip>
            )}
          </li>
        </ol>
      </nav>
      <div className="title-tools">{children}</div>
    </div>
  );
}

/** The thread this one came from, with T3's words for how, while the app still has it. */
function useOrigin(session: SessionInfo) {
  const t = useTranslation();
  const [, , views] = useSidebarPrefs();
  const view = views?.sessions.find((each) => each.id === session.id);
  const forked = !!view?.forked_from;
  const id = view?.forked_from || session.side_parent || view?.parent || undefined;
  const origin = useThreadName(id, t(forked ? "Source thread" : "Parent thread"));
  if (!id || id === session.id || !origin.known) return null;
  const title = origin.label;
  if (forked) return { id, opens: origin.opens, title, label: t("Forked from {title}", { title }) };
  return { id, opens: origin.opens, title, label: origin.opens ? t("Open parent thread: {title}", { title }) : title };
}
