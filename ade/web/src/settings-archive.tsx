import { Button } from "@rokartur/ui/button";
import { ContextMenuPanel, ContextMenuRoot, ContextMenuTrigger } from "@rokartur/ui/context-menu";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "./internationalization";
import { useMemo, useState } from "react";
import { OPTIONS_KEY } from "./side-chat-actions";
import { storedThread } from "./thread";
import { ThreadView } from "./thread-view";
import { fileSessions, sessionRecords, sidebar } from "./ipc";

export function ArchiveSettings() {
  const t = useTranslation();
  const client = useQueryClient();
  const [preview, setPreview] = useState<string>();
  const archive = useQuery({
    queryKey: ["sidebar", "archive"],
    queryFn: () =>
      sidebar({ by_project: false, folded: [], crew_shown: [], query: "", show_archived: true, show_hidden: true }),
    select: (listing) => listing.groups.flatMap((group) => group.rows.filter((row) => row.archived)),
  });
  const restore = useMutation({
    mutationFn: (id: string) => fileSessions([id], null, false),
    onSuccess: async () => {
      await Promise.all(
        ["sidebar", "sessions", "sidebar-views", "activity", OPTIONS_KEY].map((key) =>
          client.invalidateQueries({ queryKey: [key] }),
        ),
      );
    },
  });
  if (archive.isPending)
    return (
      <p role="status" className="settings-waiting">
        {t("Loading…")}
      </p>
    );
  if (archive.isError)
    return (
      <p role="alert" className="settings-alert">
        {String(archive.error)}
      </p>
    );
  if (!archive.data.length)
    return (
      <p role="status" className="settings-waiting">
        {t("No archived sessions.")}
      </p>
    );
  return (
    <>
      {restore.isError && (
        <p role="alert" className="settings-alert">
          {String(restore.error)}
        </p>
      )}
      <ul className="settings-group" aria-label={t("Archived sessions")}>
        {archive.data.map((row) => {
          const unarchive = () => restore.mutate(row.id);
          return (
            <li key={row.id} className="flex flex-wrap items-center gap-3 px-3 py-3 sm:px-4">
              <ContextMenuRoot
                label={row.title}
                items={[{ id: "unarchive", label: t("Unarchive"), onSelect: unarchive, disabled: restore.isPending }]}
              >
                <ContextMenuTrigger className="min-w-0 flex-1 text-left">
                  <span className="block truncate text-sm">{row.title}</span>
                  <span className="block truncate text-xs text-secondary" title={row.cwd}>
                    {row.cwd}
                  </span>
                </ContextMenuTrigger>
                <ContextMenuPanel />
              </ContextMenuRoot>
              <Button
                size="sm"
                variant="ghost"
                aria-expanded={preview === row.id}
                onClick={() => setPreview(preview === row.id ? undefined : row.id)}
              >
                {preview === row.id ? t("Close preview") : t("Preview")}
              </Button>
              <Button size="sm" variant="secondary" disabled={restore.isPending} onClick={unarchive}>
                {t("Unarchive")}
              </Button>
              {preview === row.id && <ArchivedPreview id={row.id} />}
            </li>
          );
        })}
      </ul>
    </>
  );
}

/** Read stored rows only. Never warm a process or mount an interactive app in an archived session. */
function ArchivedPreview({ id }: { id: string }) {
  const t = useTranslation();
  const records = useQuery({
    queryKey: ["archive-preview", id],
    queryFn: () => sessionRecords(id),
    gcTime: 0,
  });
  const rows = useMemo(
    () => storedThread(records.data?.records ?? [], null).rows.filter((row) => row.kind !== "html"),
    [records.data],
  );
  if (records.isError) return <p role="alert">{String(records.error)}</p>;
  if (!records.data) return <p role="status">{t("Loading…")}</p>;
  return (
    <section className="w-full" aria-label={t("Archived conversation")}>
      {rows.length > 0 && (
        <div className="relative h-80 overflow-hidden">
          <ThreadView
            session={id}
            rows={rows}
            live={false}
            onLink={() => {}}
            settings={{ toolCalls: records.data.tool_calls }}
          />
        </div>
      )}
      <p role="status" className="p-3 text-sm text-secondary">
        {t("This thread is archived and read-only. Unarchive it to continue.")}
      </p>
    </section>
  );
}
