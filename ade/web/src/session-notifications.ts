import { invoke } from "@tauri-apps/api/core";
import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { notify } from "./add-project-toasts";
import { localeStore, useTranslation } from "./internationalization";
import { sessions, type ActivityEntry } from "./ipc";

// Session ids survive moves between projects and panes. Never route a stale click to the current thread.
export async function openNotification(client: QueryClient, id: string, open: (id: string) => void) {
  try {
    const current = await client.fetchQuery({ queryKey: ["sessions"], queryFn: sessions, staleTime: 0 });
    if (current.some((item) => item.id === id)) return open(id);
    notify({ type: "warning", title: localeStore.get().translate("This session is no longer available.") });
  } catch {
    notify({ type: "error", title: localeStore.get().translate("Could not refresh sessions. Try again.") });
  }
}

export function attentionChanges(previous: ReadonlyMap<string, string> | undefined, entries: readonly ActivityEntry[]) {
  const waiting = new Map<string, string>();
  const fresh: ActivityEntry[] = [];
  for (const entry of entries) {
    if (!entry.unread || entry.kind === "new_worktree") continue;
    // An unanswered request may change title or timestamp. Only alert once until it is answered.
    const key = entry.kind === "needs_you" ? entry.kind : entry.kind + ":" + entry.at;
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
      announce(
        background
          .map(
            (entry) =>
              entry.title +
              ": " +
              (entry.kind === "needs_you" ? t("Needs your input") : entry.kind === "failed" ? t("Failed") : "Finished"),
          )
          .join(". "),
      );
    for (const entry of fresh) {
      const needsYou = entry.kind === "needs_you";
      void invoke<boolean>("notify", { session: entry.id, needsYou })
        .then((toast) => {
          if (!toast || previous.current?.get(entry.id) !== waiting.get(entry.id)) return;
          notify({
            type: entry.kind === "failed" ? "error" : needsYou ? "warning" : "success",
            title: entry.title,
            description: needsYou ? "Needs you" : entry.kind === "failed" ? t("Failed") : "Finished",
            action: {
              label: t("Open session"),
              onClick: () => void openNotification(client, entry.id, navigate.current),
            },
          });
        })
        .catch((error: unknown) => console.warn("Could not deliver a session notification", error));
    }
  }, [entries, client, active, announce, t]);
}
