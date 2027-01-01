import { Button } from "@rokartur/ui/button";
import { useQuery } from "@tanstack/react-query";
import { lazy, Suspense, useEffect, useId, useState, useSyncExternalStore, type ReactNode } from "react";
import { OpenInPicker } from "./external-editor";
import { remoteRead, remoteWrite } from "./file-preview-ipc";
import { pendingRemoteDrafts, remoteDraftVersion, subscribeRemoteDrafts } from "./file-remote-drafts";
import { LargeTextViewer } from "./file-preview-text";
import type { OpenFile } from "./files-tab";
import { IconButton } from "./icon";
import { useTranslation } from "./internationalization";
import type { SessionInfo } from "./ipc";

const FileEditor = lazy(async () => ({ default: (await import("./file-editor")).FileEditor }));
const permission = "filesystem:write";

function writable(source: Awaited<ReturnType<typeof remoteRead>>) {
  if (source.text === null || source.large) return null;
  return source.permissions.includes(permission) && source.revision && /^[a-f0-9]{64}$/.test(source.revision)
    ? source.revision
    : null;
}

// A remote document belongs to one host and working directory. Opening a new
// path remounts this view, so consent to load a large file does not travel.
export function RemoteFiles({
  session,
  file,
  explorer,
  granted,
  truncated,
  visible,
  inDialog,
  onBack,
}: {
  session: SessionInfo;
  file: OpenFile | null;
  explorer: ReactNode;
  granted: boolean;
  truncated: boolean;
  visible: boolean;
  inDialog: boolean;
  onBack: () => void;
}) {
  const t = useTranslation();
  const host = session.remote_host || "Remote workspace";
  const [editable, setEditable] = useState(false);
  return (
    <div className="flex h-full min-h-0 flex-col" data-file-view={file?.path}>
      <div
        data-file-toolbar=""
        className="flex h-10 min-w-0 shrink-0 items-center gap-2 border-b border-border-subtle px-2 text-xs"
      >
        {file && !inDialog && <IconButton label="Back to the files" icon="chevron-left" onClick={onBack} />}
        <span className="min-w-0 flex-1 truncate" title={host}>
          <bdi>{host}</bdi>
          {file && (
            <>
              {" "}
              / <bdi title={file.path}>{file.path}</bdi>
            </>
          )}
        </span>
        <span className="shrink-0 text-secondary">
          {(file ? editable : granted) ? t("Editing on host") : t("Read-only")}
        </span>
        <OpenInPicker
          session={session.id}
          remote
          path={file?.path}
          line={file?.line}
          column={file?.column}
          displayMode="toolbar"
        />
      </div>
      {file ? (
        <RemoteDocument session={session} file={file} visible={visible} onClose={onBack} onEditable={setEditable} />
      ) : (
        <>
          {truncated && (
            <p role="note" className="px-3 py-1 text-xs text-secondary">
              {t("Showing the first 5,000 remote files.")}
            </p>
          )}
          <div className="min-h-0 flex-1">{explorer}</div>
        </>
      )}
    </div>
  );
}

function RemoteDocument({
  session,
  file,
  visible,
  onClose,
  onEditable,
}: {
  session: SessionInfo;
  file: OpenFile;
  visible: boolean;
  onClose: () => void;
  onEditable: (value: boolean) => void;
}) {
  const t = useTranslation();
  const [allowLarge, setAllowLarge] = useState(false);
  const [disclosed, setDisclosed] = useState<number>();
  const [discarding, setDiscarding] = useState<number>();
  const view = useId();
  const scope = JSON.stringify([session.id, session.remote_host, session.remote_cwd, file.path]);
  const source = useQuery({
    queryKey: ["remote-document", scope, view, allowLarge],
    queryFn: () => remoteRead(session.id, file.path, allowLarge),
    enabled: visible,
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
    staleTime: Infinity,
  });
  const revision = !source.isError && source.data && writable(source.data);
  useEffect(() => onEditable(!!revision), [revision, onEditable]);
  useEffect(() => {
    if (!visible && !revision) {
      setDisclosed(undefined);
      setDiscarding(undefined);
    }
  }, [visible, revision]);
  useSyncExternalStore(subscribeRemoteDrafts, remoteDraftVersion);
  // Only offer the draft present when this view opens. Closing a different
  // tab later must never replace a live editor or expose the other tab's text.
  const [offered, setOffered] = useState<number | null>();
  const pending = pendingRemoteDrafts(scope);
  if (offered === undefined && !source.isPending) setOffered(pending[0]?.id ?? null);
  const draft = pending.find((entry) => entry.id === offered);
  if (draft && !source.isPending && (!revision || disclosed === undefined)) {
    const text = visible && disclosed === draft.id ? draft.reveal() : null;
    const large = source.data?.large;
    return (
      <>
        <div role="alert" className="p-3 text-sm">
          {t("Unsaved edit in this window.")}{" "}
          {large
            ? t("The host file is larger than 256 KiB. Load it to compare the versions.")
            : !revision
              ? t("Reconnect with write permission to resume editing.")
              : ""}
          <div className="mt-2 flex flex-wrap gap-2">
            {discarding === draft.id ? (
              <>
                <p className="w-full">{t("Discard the only copy of this edit? This cannot be undone.")}</p>
                <Button size="sm" variant="secondary" type="button" onClick={() => setDiscarding(undefined)}>
                  Keep edit
                </Button>
                <Button size="sm" variant="danger" type="button" onClick={draft.discard}>
                  Confirm discard
                </Button>
              </>
            ) : (
              <>
                <Button
                  size="sm"
                  variant="secondary"
                  type="button"
                  onClick={() => setDisclosed(text === null ? draft.id : undefined)}
                >
                  {revision ? "Resume editing" : text === null ? "Show unsaved edit" : "Hide unsaved edit"}
                </Button>
                {large ? (
                  <Button size="sm" variant="secondary" type="button" onClick={() => setAllowLarge(true)}>
                    Load anyway
                  </Button>
                ) : (
                  !revision && (
                    <Button size="sm" variant="secondary" type="button" onClick={() => void source.refetch()}>
                      {t("Retry")}
                    </Button>
                  )
                )}
                {text !== null && (
                  <Button size="sm" variant="danger" type="button" onClick={() => setDiscarding(draft.id)}>
                    Discard unsaved edit
                  </Button>
                )}
              </>
            )}
          </div>
        </div>
        {text !== null && (
          <LargeTextViewer
            session={session.id}
            path={file.path}
            size={new TextEncoder().encode(text).length}
            suppliedText={text}
            line={file.line}
            revision={source.dataUpdatedAt}
          />
        )}
      </>
    );
  }
  if (source.isError)
    return (
      <div role="alert" className="p-4 text-sm">
        <p className="text-danger">{String(source.error)}</p>
        <Button className="mt-2" size="sm" variant="secondary" type="button" onClick={() => void source.refetch()}>
          {t("Retry")}
        </Button>
      </div>
    );
  if (!source.data)
    return (
      <p role="status" className="p-4 text-sm text-secondary">
        {t("Loading…")}
      </p>
    );
  const { size, text, large } = source.data;
  if (large)
    return (
      <div className="p-4 text-sm text-secondary">
        <p>
          {t("This file is larger than 256 KiB. Load {size} KiB from the remote workspace?", {
            size: Math.ceil(size / 1024).toLocaleString("en-US"),
          })}
        </p>
        <Button className="mt-2" size="sm" variant="secondary" type="button" onClick={() => setAllowLarge(true)}>
          Load anyway
        </Button>
      </div>
    );
  if (text === null)
    return (
      <p role="alert" className="p-4 text-sm text-danger">
        {t("The remote file is unavailable.")}
      </p>
    );
  if (revision)
    return (
      <Suspense fallback={<p role="status">Opening editor…</p>}>
        <FileEditor
          session={session.id}
          file={file}
          revision={0}
          onClose={onClose}
          remote={{
            scope,
            resumeId: disclosed,
            text,
            revision,
            read: async () => {
              const latest = await remoteRead(session.id, file.path, allowLarge);
              const revision = writable(latest);
              if (!revision || latest.text === null) {
                onEditable(false);
                throw new Error("The host no longer permits this edit. Check filesystem:write and reopen the file.");
              }
              onEditable(true);
              return { text: latest.text, revision };
            },
            write: async (expected, value) => {
              try {
                const next = await remoteWrite(session.id, file.path, expected, value);
                onEditable(true);
                return next;
              } catch (error) {
                if (String(error).includes(permission)) onEditable(false);
                throw error;
              }
            },
          }}
        />
      </Suspense>
    );
  return (
    <LargeTextViewer
      session={session.id}
      path={file.path}
      size={size}
      suppliedText={text}
      line={file.line}
      revision={source.dataUpdatedAt}
    />
  );
}
