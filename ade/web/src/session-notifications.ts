import { invoke } from "@tauri-apps/api/core";
import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { notify } from "./add-project-toasts";
import type { ActivityKind, Happened } from "./bindings";
import { localeStore, msg, useTranslation } from "./internationalization";
import { sessions, type ActivityEntry } from "./ipc";

const EVENTS = {
  finished: { type: "success", title: msg("Thread completed") },
  failed: { type: "error", title: msg("Thread failed") },
  approval: { type: "warning", title: msg("Approval needed") },
  limit: { type: "warning", title: msg("Usage limit reached") },
  question: { type: "info", title: msg("Input needed") },
} as const satisfies Record<Happened, unknown>;

type Notice = ActivityEntry & { kind: Exclude<ActivityKind, "new_worktree"> };
const notable = (entry: ActivityEntry): entry is Notice => entry.kind !== "new_worktree";

export function happened({ kind, needs }: Notice): Happened {
  return needs ?? (kind === "needs_you" ? "question" : kind);
}

// Session ids survive moves between projects and panes. Never route a stale click to the current thread.
export async function openNotification(client: QueryClient, id: string, open: (id: string) => void) {
  try {
    const current = await client.fetchQuery({ queryKey: ["sessions"], queryFn: sessions, staleTime: 0 });
    if (current.some((item) => item.id === id)) return open(id);
    notify({ type: "warning", title: localeStore.get().translate("This thread is no longer available.") });
  } catch {
    notify({ type: "error", title: localeStore.get().translate("Could not refresh threads. Try again.") });
  }
}

export function attentionChanges(previous: ReadonlyMap<string, string> | undefined, entries: readonly ActivityEntry[]) {
  const waiting = new Map<string, string>();
  const fresh: Notice[] = [];
  for (const entry of entries) {
    if (!entry.unread || !notable(entry)) continue;
    // An unanswered request may change title or timestamp. Only alert once until it is answered.
    const key = entry.kind === "needs_you" ? happened(entry) : entry.kind + ":" + entry.at;
    waiting.set(entry.id, key);
    if (previous && previous.get(entry.id) !== key) fresh.push(entry);
  }
  return { waiting, fresh };
}

export function useSessionNotifications(
  entries: readonly ActivityEntry[] | undefined,
  open: (id: string) => void,
  announce: (message: string) => void,
  active: string | undefined,
) {
  const t = useTranslation();
  const previous = useRef<Map<string, string> | undefined>(undefined);
  const client = useQueryClient();
  const navigate = useRef(open);
  navigate.current = open;
  useEffect(() => {
    if (!entries) return;
    const { waiting, fresh } = attentionChanges(previous.current, entries);
    previous.current = waiting;
    const background = fresh.filter((entry) => entry.id !== active);
    if (background.length)
      announce(background.map((entry) => `${t(EVENTS[happened(entry)].title)}: ${entry.title}`).join(". "));
    for (const entry of fresh) {
      const event = happened(entry);
      void invoke<boolean>("notify", { session: entry.id, happened: event })
        .then((toast) => {
          if (!toast || previous.current?.get(entry.id) !== waiting.get(entry.id)) return;
          const { type, title } = EVENTS[event];
          notify({
            type,
            title: t(title),
            description: entry.title,
            action: {
              label: t("Open thread"),
              onClick: () => void openNotification(client, entry.id, navigate.current),
            },
          });
        })
        .catch((error: unknown) => console.warn("Could not deliver a thread notification", error));
    }
  }, [entries, client, active, announce, t]);
}
