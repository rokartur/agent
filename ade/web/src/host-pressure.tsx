import { Button } from "@rokartur/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { useQuery, useQueries } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState, useSyncExternalStore } from "react";
import type { HostPressure, PressureKind } from "./diagnostics-bindings";
import {
  PRESSURE_KEY,
  canHideUntilClear,
  dismiss,
  readHides,
  visibleWarnings,
  type Choice,
  type Warning,
} from "./host-pressure-model";
import { Icon } from "./icon";
import { useTranslation, type Translate } from "./internationalization";
import { useLinkedHosts } from "./linked-hosts-ipc";
import type { ThreadRow } from "./sidebar-model";

// Only poll a link while its sessions are open. Reading load on idle links would renew their 30-day leases.
let watching: string[] = [];
const listeners = new Set<() => void>();
function subscribe(notify: () => void) {
  listeners.add(notify);
  return () => {
    listeners.delete(notify);
  };
}
function update(next: string[]) {
  watching = next;
  for (const notify of listeners) notify();
}
export function useWatchPressure(id: string, connected: boolean) {
  useEffect(() => {
    if (!connected) return;
    update([...watching, id]);
    return () => {
      const next = watching.slice();
      next.splice(next.indexOf(id), 1);
      update(next);
    };
  }, [id, connected]);
}
function options(link: string | null) {
  return {
    queryKey: ["host-pressure", link],
    queryFn: () => invoke<HostPressure>("host_pressure", { link }),
    refetchInterval: 5000,
    retry: false,
    gcTime: 0,
  };
}
export function useLocalPressure() {
  const local = useQuery(options(null));
  return local.isSuccess ? local.data : undefined;
}
function title(t: Translate, kind: PressureKind) {
  switch (kind) {
    case "memory":
      return t("Low on memory");
    case "disk":
      return t("Almost out of disk space");
    case "cpu":
      return t("Machine overloaded");
    case "io":
      return t("Disk I/O waits");
  }
}
function explain(t: Translate, kind: PressureKind) {
  switch (kind) {
    case "memory":
      return t("Close unused applications or stop an agent to free memory.");
    case "disk":
      return t("Free up space on the volume holding Agent data or worktrees.");
    case "cpu":
      return t("Tasks are waiting for CPU time. Consider moving work to another computer.");
    case "io":
      return t("Tasks are waiting for disk reads or writes.");
  }
}
function stored() {
  try {
    return readHides(localStorage.getItem(PRESSURE_KEY));
  } catch {
    return [];
  }
}
type Props = { local?: HostPressure; rows: ThreadRow[]; stop: (row: ThreadRow, turn: string) => void };
export function HostWarnings({ local, rows, stop }: Props) {
  const t = useTranslation();
  const watched = useSyncExternalStore(
    subscribe,
    () => watching,
    () => watching,
  );
  const { data: hosts } = useLinkedHosts({ poll: false });
  const links =
    hosts?.enabled && !hosts.locked
      ? hosts.links.filter((link) => watched.includes(link.id) && link.status === "reachable")
      : [];
  const samples = useQueries({ queries: links.map((link) => options(link.id)) });
  const [hidden, setHidden] = useState(stored);
  const [open, setOpen] = useState(false);
  const [, tick] = useState(0);
  useEffect(() => {
    const changed = (e: StorageEvent) => {
      if (e.key === PRESSURE_KEY || e.key === null) setHidden(stored());
    };
    window.addEventListener("storage", changed);
    return () => window.removeEventListener("storage", changed);
  }, []);
  const reports: Warning[] = local ? [{ ...local, host: "local", label: t("This computer") }] : [];
  samples.forEach((s, i) => {
    if (s.isSuccess) reports.push({ ...s.data, host: links[i].environment, label: links[i].label, agents: [] });
  });
  const now = Date.now();
  const next = Math.min(...hidden.flatMap((h) => (h.until !== null && h.until > now ? [h.until] : [])));
  useEffect(() => {
    if (!Number.isFinite(next)) return;
    const timer = setTimeout(() => tick((n) => n + 1), Math.min(86400000, Math.max(1, next - Date.now() + 1)));
    return () => clearTimeout(timer);
  }, [next]);
  const shown = visibleWarnings(reports, hidden, now);
  useEffect(() => {
    if (!shown.length) setOpen(false);
  }, [shown.length]);
  if (!shown.length) return null;
  const hide = (choice: Choice) => {
    const saved = dismiss(hidden, shown, choice, Date.now());
    setHidden(saved);
    setOpen(false);
    try {
      localStorage.setItem(PRESSURE_KEY, JSON.stringify(saved));
    } catch {
      /* In-memory until the window closes. */
    }
  };
  const label = shown.map((r) => r.label + " · " + r.notices.map((n) => title(t, n.kind)).join(", ")).join(" · ");
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        aria-label={label}
        title={label}
        data-host-pressure=""
        className="inline-flex size-7 items-center justify-center rounded-lg text-warning hover:bg-surface-muted"
      >
        <Icon name="triangle-alert" />
      </PopoverTrigger>
      <PopoverContent>
        <div className="grid max-h-[70vh] w-72 gap-3 overflow-y-auto p-2 text-sm">
          {shown.map(({ host, label, notices, agents }) => (
            <section key={host} aria-label={label} className="grid gap-2">
              <p className="truncate text-xs text-secondary">{label}</p>
              {notices.map((n) => (
                <div key={n.kind}>
                  <h3 className="font-medium">{title(t, n.kind)}</h3>
                  <p className="text-xs text-secondary">{explain(t, n.kind)}</p>
                </div>
              ))}
              {notices.some((n) => n.kind === "memory" || n.kind === "cpu") &&
                agents.map((agent) => {
                  const row = rows.find((r) => r.id === agent.session);
                  if (!row) return null;
                  return (
                    <div key={row.id} className="flex items-center gap-2">
                      <div className="grid min-w-0 flex-1">
                        <span className="truncate">{row.title}</span>
                        <span className="text-xs text-secondary">
                          {Math.round(agent.bytes / 1048576)} MiB
                          {agent.cpu != null && ` · ${Math.round(agent.cpu)}% CPU`}
                        </span>
                      </div>
                      <Button
                        size="sm"
                        variant="ghost"
                        className="text-danger"
                        onClick={() => {
                          setOpen(false);
                          stop(row, agent.turn);
                        }}
                      >
                        {t("Force stop")}
                      </Button>
                    </div>
                  );
                })}
            </section>
          ))}
          <div role="group" aria-label={t("Dismiss notice")} className="grid gap-1 border-t border-border pt-2">
            {canHideUntilClear(shown) && (
              <Button variant="ghost" size="sm" onClick={() => hide("clear")}>
                {t("Until it clears")}
              </Button>
            )}
            <Button variant="ghost" size="sm" onClick={() => hide("hour")}>
              {t("For 1 hour")}
            </Button>
            <Button variant="ghost" size="sm" onClick={() => hide("tomorrow")}>
              {t("Until tomorrow")}
            </Button>
          </div>
        </div>
      </PopoverContent>
    </Popover>
  );
}
