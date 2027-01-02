// Removing a project: what goes with it is said before anything is deleted. The words follow T3 Code,
// packages/client-runtime/src/state/projectRemoval.ts at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { notify } from "./add-project-toasts";
import type { ProjectThreads } from "./bindings";
import { useTranslation } from "./internationalization";
import { projectThreads, removeProject } from "./ipc";
import { ConfirmDialog, Mono } from "./tool-settings-layout";

type Asked = { path: string; name: string; threads: ProjectThreads };

/** `ask` opens the question over `dialog`, which the caller draws. */
export function useProjectRemoval(onRemoved?: () => void) {
  const t = useTranslation();
  const client = useQueryClient();
  const [asked, setAsked] = useState<Asked | null>(null);
  const failed = (error: unknown) =>
    notify({ type: "error", title: t("Failed to remove project"), description: String(error) });
  const ask = useMutation({
    mutationFn: async ({ path, name }: { path: string; name: string }) => ({
      path,
      name,
      threads: await projectThreads(path),
    }),
    onSuccess: setAsked,
    onError: failed,
  });
  const remove = async ({ path, threads }: Asked) => {
    try {
      await removeProject(path, threads.ids);
    } catch (error) {
      failed(error);
      return true;
    }
    onRemoved?.();
    await Promise.all(
      ["projects", "project-form", "project-thread-defaults", "sidebar", "sidebar-views", "sessions", "activity"].map(
        (key) => client.invalidateQueries({ queryKey: [key] }),
      ),
    );
    return true;
  };
  const question = ({ name, threads: { count } }: Asked) => {
    if (count === 0) return t('Remove project "{name}"?', { name });
    if (count === 1) return t('Remove project "{name}" and delete its thread?', { name });
    return t('Remove project "{name}" and delete its {count} threads?', { name, count });
  };
  const dialog = asked && (
    <ConfirmDialog
      title={question(asked)}
      description={
        asked.threads.count > 0
          ? t("Archived threads are counted and deleted too. Provider sessions are kept. This cannot be undone.")
          : t("This removes only the project's entry and its settings. This cannot be undone.")
      }
      confirmLabel={t("Remove project")}
      danger
      onConfirm={() => remove(asked)}
      onClose={() => setAsked(null)}
    >
      <p className="text-sm text-muted">
        {t("The files in this folder are not touched:")} <Mono>{asked.path}</Mono>
      </p>
    </ConfirmDialog>
  );
  return { ask: ask.mutate, busy: ask.isPending, dialog };
}
