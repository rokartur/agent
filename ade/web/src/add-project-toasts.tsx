// Add project's toasts, after T3 Code's: one per background clone (Cloning, Cloned, Failed to clone, Cancelled cloning)
// and the palette's own notices (Created, Failed to add project). Clones come from a polled query, so every window
// follows them. A clone toast the user closed stays closed for that attempt, unless the clone then fails.
import {
  ToastStackAction,
  ToastStackClose,
  ToastStackIcon,
  ToastStackProvider,
  ToastStackText,
  ToastStackViewport,
  useToastStack,
  useToastStackItem,
  type ToastOptions,
} from "@rokartur/ui/toast-stack";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { useTranslation } from "./internationalization";
import { cancelClone, clones, errorText, retryClone } from "./project-sources-ipc";
import {
  cloneDisplayName,
  cloneProgressSummary,
  cloneSendBlockReason,
  type ClonePhase,
  type CloneSnapshot,
} from "./project-sources-model";

export { cloneSendBlockReason };

export const CLONES_KEY = ["project-clones"] as const;
/** How often a window asks after running clones: git redraws its progress about this fast. */
const POLL_MS = 400;
/** Notices raised while no toaster is mounted wait, up to this many. */
const QUEUE_LIMIT = 20;

let queue: ToastOptions[] = [];
const listeners = new Set<() => void>();

/** Shows a notice in the Add project toaster, now or as soon as one mounts. */
export function notify(notice: ToastOptions): void {
  queue = [...queue, notice].slice(-QUEUE_LIMIT);
  for (const listener of listeners) listener();
}

/** Every clone the app tracks: running, failed or cancelled, and those done in the last 30 seconds. */
export function useProjectClones(): CloneSnapshot[] {
  const query = useQuery({
    queryKey: CLONES_KEY,
    queryFn: clones,
    refetchInterval: (state) => (state.state.data?.some((clone) => clone.phase === "running") ? POLL_MS : false),
  });
  return query.data ?? [];
}

/** The clone of project `path`, while the app tracks one. */
export function useProjectClone(path: string | null | undefined): CloneSnapshot | null {
  const all = useProjectClones();
  return path ? (all.find((clone) => clone.path === path) ?? null) : null;
}

export type CloneBanner = {
  tone: "progress" | "error" | "info";
  title: string;
  description: string;
  action: "cancel" | "retry";
};

/** The banner over a project whose clone has not finished, as T3 Code shows it above the composer. */
export function cloneBannerFor(snapshot: CloneSnapshot | null | undefined): CloneBanner | null {
  if (!snapshot || snapshot.phase === "done") return null;
  const name = cloneDisplayName(snapshot);
  if (snapshot.phase === "running") {
    return {
      tone: "progress",
      title: `Cloning ${name}`,
      description: cloneProgressSummary(snapshot),
      action: "cancel",
    };
  }
  if (snapshot.phase === "failed") {
    return {
      tone: "error",
      title: `Failed to clone ${name}`,
      description: snapshot.error ?? "The clone failed.",
      action: "retry",
    };
  }
  return {
    tone: "info",
    title: `Cancelled cloning ${name}`,
    description: "Retry to bring in the repository.",
    action: "retry",
  };
}

type CloneActions = { cancel: (path: string) => void; retry: (path: string) => void; open: (path: string) => void };

/** The toast a clone shows in its phase. */
export function cloneToast(snapshot: CloneSnapshot, actions: CloneActions): ToastOptions {
  const id = `clone:${snapshot.path}`;
  const name = cloneDisplayName(snapshot);
  switch (snapshot.phase) {
    case "running":
      return {
        id,
        type: "loading",
        title: `Cloning ${name}`,
        description: cloneProgressSummary(snapshot),
        action: { label: "Cancel", onClick: () => actions.cancel(snapshot.path) },
      };
    case "done":
      return {
        id,
        type: "success",
        title: `Cloned ${name}`,
        description: snapshot.path,
        duration: 8000,
        action: { label: "Open project", onClick: () => actions.open(snapshot.path) },
      };
    case "failed":
      return {
        id,
        type: "error",
        title: `Failed to clone ${name}`,
        description: snapshot.error ?? "The clone failed.",
        action: { label: "Retry", onClick: () => actions.retry(snapshot.path) },
      };
    case "cancelled":
      return {
        id,
        type: "info",
        title: `Cancelled cloning ${name}`,
        description: snapshot.path,
        action: { label: "Retry", onClick: () => actions.retry(snapshot.path) },
      };
  }
}

/** Whether a clone toast shows: not while its project is in view (running or done), not after the user closed it. */
export function cloneToastVisible(
  snapshot: CloneSnapshot,
  activeProject: string | null,
  closedIn: ClonePhase | undefined,
): boolean {
  if (activeProject === snapshot.path && (snapshot.phase === "running" || snapshot.phase === "done")) return false;
  if (closedIn === undefined) return true;
  return closedIn === "running" && snapshot.phase === "failed";
}

/** Mounted once, inside the QueryClientProvider: the toast stack Add project and its clones report to. */
export function AddProjectToaster({
  openProject,
  activeProject,
}: {
  openProject: (path: string) => void;
  /** The project the window shows, whose clone the banner reports instead. */
  activeProject: string | null;
}) {
  const closed = useRef(new Map<string, ClonePhase>());
  const attempts = useRef(new Map<string, { attempt: string; phase: ClonePhase }>());
  const recordClose = (id: string) => {
    const shown = attempts.current.get(id);
    if (shown) closed.current.set(shown.attempt, shown.phase);
  };
  return (
    <ToastStackProvider limit={5}>
      <NoticeBridge />
      <CloneToasts openProject={openProject} activeProject={activeProject} closed={closed} attempts={attempts} />
      <ToastStackViewport label="Add project notifications" className="add-project-toasts">
        <ToastStackIcon />
        <ToastStackText />
        <ToastStackAction />
        <RecordedClose onClose={recordClose} />
      </ToastStackViewport>
    </ToastStackProvider>
  );
}

/** The same stack without the clones, for a tab's own window: the main one reports those. */
export function NoticeToaster() {
  const t = useTranslation();
  return (
    <ToastStackProvider limit={5}>
      <NoticeBridge />
      <ToastStackViewport label={t("Notifications")} className="add-project-toasts">
        <ToastStackIcon />
        <ToastStackText />
        <ToastStackAction />
        <ToastStackClose />
      </ToastStackViewport>
    </ToastStackProvider>
  );
}

function RecordedClose({ onClose }: { onClose: (id: string) => void }) {
  const { toast } = useToastStackItem();
  return (
    <span className="contents" onClickCapture={() => onClose(toast.id)}>
      <ToastStackClose />
    </span>
  );
}

function NoticeBridge() {
  const { toast } = useToastStack();
  useEffect(() => {
    const flush = () => {
      const waiting = queue;
      queue = [];
      for (const notice of waiting) toast(notice);
    };
    listeners.add(flush);
    flush();
    return () => {
      listeners.delete(flush);
    };
  }, [toast]);
  return null;
}

function CloneToasts({
  openProject,
  activeProject,
  closed,
  attempts,
}: {
  openProject: (path: string) => void;
  activeProject: string | null;
  closed: { current: Map<string, ClonePhase> };
  attempts: { current: Map<string, { attempt: string; phase: ClonePhase }> };
}) {
  const { toast, dismiss } = useToastStack();
  const all = useProjectClones();
  const queryClient = useQueryClient();
  const shown = useRef(new Map<string, { id: string; signature: string }>());
  const sequence = useRef(0);
  const open = useRef(openProject);
  open.current = openProject;

  useEffect(() => {
    const refresh = () => void queryClient.invalidateQueries({ queryKey: CLONES_KEY });
    async function act(action: Promise<unknown>, title: string) {
      try {
        await action;
      } catch (error) {
        notify({ type: "error", title, description: errorText(error, "") });
      } finally {
        refresh();
      }
    }
    const actions: CloneActions = {
      cancel: (path) => void act(cancelClone(path), "Could not cancel the clone"),
      retry: (path) => void act(retryClone(path), "Could not retry the clone"),
      open: (path) => open.current(path),
    };
    const live = new Set<string>();
    for (const snapshot of all) {
      const options = cloneToast(snapshot, actions);
      const key = options.id!;
      const previous = shown.current.get(key);
      live.add(key);
      const attempt = `${snapshot.path}\u0000${snapshot.started_at}`;
      if (!cloneToastVisible(snapshot, activeProject, closed.current.get(attempt))) {
        if (previous) {
          shown.current.delete(key);
          attempts.current.delete(previous.id);
          dismiss(previous.id);
        }
        continue;
      }
      // The stack keeps a dismissed item inert during its exit animation. A fast failure
      // can arrive before that animation ends. Reuse an ID only for a still-visible item.
      const id = previous?.id ?? key + ":" + ++sequence.current;
      attempts.current.set(id, { attempt, phase: snapshot.phase });
      const signature = JSON.stringify([attempt, options.type, options.title, options.description]);
      if (previous?.signature === signature) continue;
      shown.current.set(key, { id, signature });
      toast({ ...options, id });
    }
    for (const [key, item] of shown.current) {
      if (live.has(key)) continue;
      shown.current.delete(key);
      attempts.current.delete(item.id);
      dismiss(item.id);
    }
  }, [all, activeProject, toast, dismiss, queryClient, closed, attempts]);
  return null;
}
