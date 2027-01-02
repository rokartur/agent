// Settings → Archive: the archived threads by project, with a search, a read-only preview, Unarchive and Delete.
// Adapted from T3 Code, apps/web/src/components/settings/ArchivedThreadsPanel.tsx and components/PageEmptyState.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { ContextMenuPanel, ContextMenuRoot, ContextMenuTrigger } from "@rokartur/ui/context-menu";
import { SearchField } from "@rokartur/ui/search-field";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useMemo, useState, type ReactNode } from "react";
import type { IconName } from "../icons";
import { notify } from "./add-project-toasts";
import { relativeTime } from "./diagnostics-model";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { ARCHIVED_ROWS, fileSessions, sessionRecords } from "./ipc";
import { useRowMotion } from "./row-motion";
import { archiveGroups, type ArchivedThread } from "./settings-archive-model";
import { SettingsEmpty, SettingsTile } from "./settings-empty";
import { SettingsGroup, SettingsLoading, SettingsRow, SettingsSection, SettingsTooltip } from "./settings-layout";
import { OPTIONS_KEY } from "./side-chat-actions";
import { confirmation, ConfirmDialog, type Confirmation } from "./sidebar-dialogs";
import { deleteSessions, previewDeletion, type Removal } from "./sidebar-ipc";
import { useSidebarPrefs, useViews } from "./sidebar-prefs";
import { ProjectMark } from "./sidebar-row";
import { storedThread } from "./thread";
import { ThreadView } from "./thread-view";

type PendingDelete = { id: string; trees: Removal[]; request: Confirmation };

/** `project` is the folder the page is about, or null for every project. */
export function ArchiveSettings({ project }: { project: string | null }) {
  const t = useTranslation();
  const client = useQueryClient();
  const [prefs] = useSidebarPrefs();
  const views = useViews();
  const [query, setQuery] = useState("");
  const [preview, setPreview] = useState<string>();
  const [asked, setAsked] = useState<PendingDelete | null>(null);
  const archive = useQuery(ARCHIVED_ROWS);
  const threads = useMemo(() => {
    const times = new Map(views.data?.sessions.map((session) => [session.id, session]));
    return (archive.data ?? []).map(({ id, title, cwd, project, project_label }): ArchivedThread => {
      const { updated, created, archived_at } = times.get(id) ?? {};
      return { id, title, cwd, project, project_label, updated, created, archived: archived_at ?? undefined };
    });
  }, [archive.data, views.data]);
  const reread = () =>
    Promise.all(
      ["sidebar", "sessions", "sidebar-views", "activity", OPTIONS_KEY].map((key) =>
        client.invalidateQueries({ queryKey: [key] }),
      ),
    );
  const failed = (title: string) => (error: unknown) => notify({ type: "error", title, description: String(error) });
  const restore = useMutation({
    mutationFn: (id: string) => fileSessions([id], null, false),
    onSuccess: reread,
    onError: failed(t("Failed to unarchive thread")),
  });
  const erase = useMutation({
    mutationFn: ({ id, trees }: { id: string; trees: Removal[] }) => deleteSessions([id], trees),
    onSuccess: reread,
    onError: failed(t("Failed to delete thread")),
  });
  const ask = useMutation({
    mutationFn: (thread: ArchivedThread) => previewDeletion([thread.id]),
    onSuccess: (trees, { id, title }) => {
      if (!prefs.confirmDelete && trees.length === 0) return erase.mutate({ id, trees });
      const request = confirmation("delete", [title]);
      if (trees.length > 0) {
        request.trees = trees;
        request.action = trees.length === 1 ? "Remove worktree and delete" : "Remove worktrees and delete";
      }
      setAsked({ id, trees, request });
    },
    onError: failed(t("Failed to delete thread")),
  });
  const busy = restore.isPending || erase.isPending || ask.isPending;

  if (archive.isPending) return <SettingsLoading />;
  if (archive.isError)
    return (
      <SettingsSection id="archive" title={t("Archive")}>
        <SettingsGroup>
          <SettingsRow
            title={t("Could not load archived threads")}
            description={<span role="alert">{String(archive.error)}</span>}
          />
        </SettingsGroup>
      </SettingsSection>
    );
  if (archiveGroups(threads, project, "").length === 0) return <NothingArchived />;
  const groups = archiveGroups(threads, project, query);
  return (
    <>
      <div id="archive" tabIndex={-1} className="settings-archive-search">
        <SearchField
          label={t("Search archived threads")}
          hideLabel
          placeholder={t("Search archived threads")}
          autoComplete="off"
          spellCheck={false}
          value={query}
          onValueChange={setQuery}
          onKeyDown={(event) => {
            if (event.key !== "Escape" || event.nativeEvent.isComposing || !query) return;
            // Escape clears the search first; pressed again it closes the page.
            event.preventDefault();
            event.stopPropagation();
            setQuery("");
          }}
        />
      </div>
      {groups.length === 0 && (
        <div role="status">
          <SettingsEmpty
            icon="search"
            title={t("No matching archived threads")}
            description={t("Try another title, project, or environment.")}
          />
        </div>
      )}
      {groups.map((group) => (
        <SettingsSection
          key={group.project}
          title={
            <span className="flex items-center gap-2">
              <ProjectMark label={group.label} icon={prefs.projectIcons[group.project]} />
              {group.label}
            </span>
          }
        >
          <ArchivedRows threads={group.threads} query={query}>
            {(thread) => (
              <ArchivedRow
                key={thread.id}
                thread={thread}
                busy={busy}
                shown={preview === thread.id}
                onPreview={() => setPreview(preview === thread.id ? undefined : thread.id)}
                onUnarchive={() => restore.mutate(thread.id)}
                onDelete={() => ask.mutate(thread)}
              />
            )}
          </ArchivedRows>
        </SettingsSection>
      ))}
      <ConfirmDialog
        request={asked?.request ?? null}
        onClose={() => setAsked(null)}
        onConfirm={() => {
          if (asked) erase.mutate(asked);
          setAsked(null);
        }}
      />
    </>
  );
}

function ArchivedRows({
  threads,
  query,
  children,
}: {
  threads: readonly ArchivedThread[];
  query: string;
  children: (thread: ArchivedThread) => ReactNode;
}) {
  const group = useRowMotion(threads, (thread) => thread.id, query);
  return <SettingsGroup ref={group}>{threads.map(children)}</SettingsGroup>;
}

function ArchivedRow({
  thread,
  busy,
  shown,
  onPreview,
  onUnarchive,
  onDelete,
}: {
  thread: ArchivedThread;
  busy: boolean;
  shown: boolean;
  onPreview: () => void;
  onUnarchive: () => void;
  onDelete: () => void;
}) {
  const t = useTranslation();
  const { title } = thread;
  const ago = (at: number) => relativeTime(Date.now() - at, t).label;
  return (
    <div className="settings-archive-row" data-item-key={thread.id}>
      <ContextMenuRoot
        label={title}
        items={[
          { id: "preview", label: shown ? t("Close preview") : t("Preview"), onSelect: onPreview },
          { id: "unarchive", label: t("Unarchive"), onSelect: onUnarchive, disabled: busy },
          { id: "delete", label: t("Delete"), onSelect: onDelete, disabled: busy, destructive: true },
        ]}
      >
        <ContextMenuTrigger className="block w-full text-left">
          <SettingsRow
            title={<span dir="auto">{title}</span>}
            description={
              thread.updated !== undefined && thread.created !== undefined ? (
                <span title={thread.cwd}>
                  {thread.archived === undefined
                    ? t("Updated {updated} · Created {created}", {
                        updated: ago(thread.updated),
                        created: ago(thread.created),
                      })
                    : t("Archived {archived} · Created {created}", {
                        archived: ago(thread.archived),
                        created: ago(thread.created),
                      })}
                </span>
              ) : (
                thread.cwd
              )
            }
            control={
              <div className="flex shrink-0 items-center gap-2">
                <RowButton
                  icon="eye"
                  label={shown ? t("Close preview") : t("Preview")}
                  name={shown ? t("Close preview of {title}", { title }) : t("Preview {title}", { title })}
                  expanded={shown}
                  onClick={onPreview}
                />
                <RowButton
                  icon="archive-restore"
                  label={t("Unarchive")}
                  name={t("Unarchive {title}", { title })}
                  disabled={busy}
                  onClick={onUnarchive}
                />
                <RowButton
                  icon="delete"
                  label={t("Delete")}
                  name={t("Delete {title}", { title })}
                  destructive
                  disabled={busy}
                  onClick={onDelete}
                />
              </div>
            }
          />
        </ContextMenuTrigger>
        <ContextMenuPanel />
      </ContextMenuRoot>
      {shown && <ArchivedPreview id={thread.id} />}
    </div>
  );
}

function RowButton({
  icon,
  label,
  name,
  expanded,
  destructive,
  disabled,
  onClick,
}: {
  icon: IconName;
  label: string;
  name: string;
  expanded?: boolean;
  destructive?: boolean;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <SettingsTooltip label={label}>
      <Button
        type="button"
        variant="secondary"
        size="sm"
        aria-label={name}
        aria-expanded={expanded}
        disabled={disabled}
        className={destructive ? "text-danger" : undefined}
        onClick={onClick}
      >
        <Icon name={icon} className="size-3.5" />
      </Button>
    </SettingsTooltip>
  );
}

function NothingArchived() {
  const t = useTranslation();
  return (
    <section id="archive" tabIndex={-1} className="settings-archive-empty">
      <SettingsEmpty
        icon="archive"
        title={t("No archived threads")}
        description={t("Threads you archive stay here and can be restored at any time.")}
      >
        <div className="settings-empty-tiles">
          <SettingsTile icon="archive" title={t("Archive a thread")} description={t("From its menu in the sidebar.")} />
          <SettingsTile icon="check" title={t("Settled threads")} description={t("Cleared from Settled.")} />
        </div>
      </SettingsEmpty>
    </section>
  );
}

/** Read stored rows only. Never warm a process or mount an interactive app in an archived thread. */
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
  if (records.isError)
    return (
      <p role="alert" className="px-4 pb-3 text-sm text-danger">
        {String(records.error)}
      </p>
    );
  if (!records.data) return <SettingsLoading />;
  return (
    <section className="w-full animate-rise" aria-label={t("Archived conversation")}>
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
