import { Button } from "@rokartur/ui/button";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "./internationalization";
import { projects } from "./ipc";

type NativeSession = { id: string; title: string; updated: string; thread: string | null; can_delete: boolean };
type Props = { provider: string; account: string; project?: string; openSession: (id: string) => void };

export function ProviderSessions({ provider, account, project, openSession }: Props) {
  const t = useTranslation();
  const list = useQuery({ queryKey: ["projects"], queryFn: projects });
  const [picked, select] = useState(project);
  const cwd = list.data?.find((row) => row.path === picked)?.path ?? list.data?.[0]?.path;
  return (
    <section aria-label={t("Native sessions")} className="space-y-2">
      <h4 className="text-sm font-semibold">{t("Native sessions")}</h4>
      <p className="text-xs text-secondary">
        {t("List sessions starts this agent in the selected project. Import a conversation to continue it here.")}
      </p>
      {list.error ? (
        <p role="alert">{String(list.error)}</p>
      ) : !cwd ? (
        <p className="text-sm">{list.isPending ? t("Reading projects…") : t("Add a project to see its sessions.")}</p>
      ) : (
        <>
          <SelectRoot
            label={t("Session project")}
            value={cwd}
            options={list.data?.map((row) => ({ value: row.path, label: row.name + " · " + row.path })) ?? []}
            onValueChange={select}
          >
            <SelectControl>
              <SelectTrigger aria-label={t("Session project")} className="max-w-full truncate" />
              <SelectPopup />
            </SelectControl>
          </SelectRoot>
          <SessionList
            key={JSON.stringify([provider, account, cwd])}
            provider={provider}
            account={account}
            cwd={cwd}
            openSession={openSession}
          />
        </>
      )}
    </section>
  );
}

function SessionList({ provider, account, cwd, openSession }: Props & { cwd: string }) {
  const t = useTranslation();
  const client = useQueryClient();
  const scroll = useRef<HTMLDivElement>(null);
  const active = useRef(false);
  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);
  const [error, warn] = useState("");
  const [confirm, setConfirm] = useState<string>();
  const [busy, working] = useState(false);
  const [rows, setRows] = useState<NativeSession[]>();
  const virtual = useVirtualizer({
    count: rows?.length ?? 0,
    getScrollElement: () => scroll.current,
    estimateSize: () => 56,
    overscan: 5,
  });
  async function request(row?: NativeSession, remove = false) {
    if (busy) return;
    warn("");
    setConfirm(undefined);
    working(true);
    try {
      const result = row?.thread
        ? [row]
        : await invoke<NativeSession[]>("provider_sessions", {
            provider,
            account,
            cwd,
            selection: row?.id ?? null,
            remove,
          });
      if (!row || remove) {
        setRows(result);
        if (!remove) scroll.current?.scrollTo(0, 0);
        return;
      }
      const thread = result.find((item) => item.id === row.id)?.thread;
      if (!thread) throw new Error(t("The agent did not return this session."));
      await client.invalidateQueries({ queryKey: ["sessions"] });
      if (active.current) openSession(thread);
    } catch (cause) {
      warn(String(cause));
    } finally {
      working(false);
    }
  }
  return (
    <>
      <Button size="sm" variant="secondary" disabled={busy} onClick={() => void request()}>
        {t("List sessions")}
      </Button>
      {busy && <p role="status">{t("Reading sessions…")}</p>}
      {error && (
        <p role="alert" className="text-sm text-danger">
          {error}
        </p>
      )}
      {rows?.length === 0 && !busy && <p role="status">{t("No sessions in this project.")}</p>}
      <div ref={scroll} className="max-h-64 overflow-auto">
        <div style={{ height: virtual.getTotalSize(), position: "relative" }}>
          {virtual.getVirtualItems().map(({ index, start }) => {
            const row = rows![index];
            return (
              <div
                key={row.id}
                style={{ transform: "translateY(" + start + "px)" }}
                className="absolute inset-x-0 top-0 flex h-14 items-center justify-between gap-2"
              >
                <div className="min-w-0 text-sm">
                  <p className="truncate" title={row.title || row.id}>
                    {row.title || row.id}
                  </p>
                  <p className="truncate text-xs text-secondary">{row.updated}</p>
                </div>
                <div className="flex shrink-0 gap-1">
                  {confirm === row.id ? (
                    <>
                      <Button size="sm" variant="secondary" disabled={busy} onClick={() => setConfirm(undefined)}>
                        {t("Cancel")}
                      </Button>
                      <Button
                        size="sm"
                        variant="secondary"
                        className="text-danger"
                        disabled={busy}
                        onClick={() => void request(row, true)}
                      >
                        {t("Permanently delete")}
                      </Button>
                    </>
                  ) : (
                    <>
                      <Button size="sm" variant="secondary" disabled={busy} onClick={() => void request(row)}>
                        {row.thread ? t("Resume") : t("Import and resume")}
                      </Button>
                      {row.can_delete && !row.thread && (
                        <Button
                          size="sm"
                          variant="secondary"
                          disabled={busy}
                          aria-label={t("Delete {name}", { name: row.title || row.id })}
                          onClick={() => setConfirm(row.id)}
                        >
                          {t("Delete")}
                        </Button>
                      )}
                    </>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </>
  );
}
