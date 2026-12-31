// The `/env` window: where the next session starts. It lists this computer and the computers of the tailnet as the
// last refresh left them, asks again once, and starts a session with the command Rust builds for the picked one.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useHotkey } from "@tanstack/react-hotkeys";
import { composing } from "./keys";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { EnvironmentIcon } from "./environment-icons";
import {
  AUTO,
  LOCAL,
  environmentLaunch,
  environmentSave,
  environmentUnsave,
  environmentPlace,
  environmentsRefresh,
  environmentsView,
} from "./environment-ipc";
import { hostStatus, startable } from "./environment-model";
import { ENVIRONMENTS_QUERY } from "./environment-page";
import { useTranslation } from "./internationalization";

export function EnvironmentPicker({
  cwd,
  cycleFrom,
  current,
  start,
  manage,
  close,
}: {
  /** The folder the session starts in, which load balancing weighs. */
  cwd: string;
  cycleFrom?: string;
  current?: string;
  start: (command: string[], environment: string) => void | Promise<void>;
  /** Opens the environments page, when the window can. */
  manage?: () => void;
  close: () => void;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const view = useQuery({ queryKey: ENVIRONMENTS_QUERY, queryFn: environmentsView });
  const [asking, setAsking] = useState(true);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");

  useEffect(() => {
    let live = true;
    void environmentsRefresh()
      .then((next) => live && client.setQueryData(ENVIRONMENTS_QUERY, next))
      .catch((failure) => live && setError(String(failure)))
      .finally(() => live && setAsking(false));
    return () => {
      live = false;
    };
  }, [client]);

  const list = useRef<HTMLUListElement>(null);
  const cycled = useRef(false);
  useEffect(() => {
    if (asking || !cycleFrom || cycled.current || !list.current) return;
    const hosts = Array.from(list.current.querySelectorAll<HTMLButtonElement>("button[data-host]:enabled"));
    if (!hosts.length) return;
    const current = hosts.findIndex((button) => button.dataset.host === cycleFrom);
    hosts[(current + 1) % hosts.length]?.focus();
    cycled.current = true;
  }, [asking, cycleFrom, view.data]);
  const [name, setName] = useState<string | null>(null);
  const [armed, arm] = useState<string | null>(null);
  // TanStack publishes the changed list asynchronously. Wait for the saved
  // row to mount before returning focus from the name field.
  const [focusHost, setFocusHost] = useState<string | null>(null);
  useLayoutEffect(() => {
    if (!focusHost || name !== null || busy) return;
    const target = Array.from(list.current?.querySelectorAll<HTMLButtonElement>("button") ?? []).find(
      (button) => button.dataset.host === focusHost,
    );
    if (!target || target.disabled) return;
    target.focus();
    setFocusHost(null);
  }, [focusHost, name, busy, view.data]);
  const save = async (value: string, remove: boolean) => {
    if (busy || asking) return;
    arm(null);
    setBusy(value);
    setError("");
    try {
      const next = await (remove ? environmentUnsave(value) : environmentSave(value));
      client.setQueryData(ENVIRONMENTS_QUERY, next);
      setName(null);
      setFocusHost(remove ? LOCAL : value);
    } catch (failure) {
      setError(String(failure));
    } finally {
      setBusy("");
    }
  };
  useHotkey(
    "D",
    (event) => {
      if (event.repeat || composing(event) || !(event.target instanceof HTMLButtonElement)) return;
      const id = event.target.dataset.saved;
      const host = view.data?.hosts.find((h) => h.id === id && h.saved);
      if (!host) return;
      if (armed === host.id) void save(host.id, true);
      else arm(host.id);
    },
    { target: list, enabled: !!current && !asking && !busy && name === null, requireReset: true },
  );
  const pick = async (id: string) => {
    if (busy || id === current) return;
    setBusy(id);
    setError("");
    try {
      if (id === AUTO) {
        const placed = await environmentPlace(cwd);
        await start(placed.command, placed.name);
      } else await start(await environmentLaunch(id), id);
      close();
    } catch (failure) {
      setError(String(failure));
    }
    setBusy("");
  };

  const data = view.data;
  const row =
    "flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-surface-muted disabled:opacity-60 disabled:hover:bg-transparent";
  return (
    <Dialog
      open
      onOpenChange={(shown, details) => {
        if (shown || busy) return;
        if (name !== null && details.reason === "escape-key") {
          setName(null);
          setError("");
          setFocusHost(LOCAL);
        } else close();
      }}
    >
      <DialogPopup
        className="w-[32rem] max-w-[94vw]"
        initialFocus={current ? () => list.current?.querySelector("button:enabled") ?? null : undefined}
      >
        <DialogHeader title="Start a session on" description="Sessions reach your other computers over your tailnet." />
        <DialogBody>
          {error && (
            <p role="alert" className="mb-2 text-sm text-danger">
              {error}
            </p>
          )}
          {name !== null && (
            <form
              className="flex items-end gap-2"
              onSubmit={(event) => {
                event.preventDefault();
                if (name.trim()) void save(name.trim(), false);
              }}
            >
              <label className="grid flex-1 gap-1 text-sm">
                Tailscale name
                <input
                  autoFocus
                  className="rounded-md border border-border px-2 py-1"
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                  disabled={!!busy}
                />
              </label>
              <Button type="submit" disabled={!!busy || !name.trim()}>
                {t("Save")}
              </Button>
            </form>
          )}
          <ul
            ref={list}
            aria-label={t("Environments")}
            hidden={name !== null}
            className={name !== null ? "hidden" : "grid gap-1"}
            onBlur={() => arm(null)}
            onKeyDown={(event) => {
              if (event.key.toLowerCase() !== "d") arm(null);
              if (
                busy ||
                composing(event.nativeEvent) ||
                event.altKey ||
                event.ctrlKey ||
                event.metaKey ||
                event.shiftKey
              )
                return;
              if (event.key === "ArrowDown" || event.key === "ArrowUp") {
                event.preventDefault();
                const buttons = Array.from(event.currentTarget.querySelectorAll<HTMLButtonElement>("button:enabled"));
                const index = buttons.indexOf(event.target as HTMLButtonElement);
                buttons[index + (event.key === "ArrowDown" ? 1 : -1)]?.focus();
              }
              if (event.key === "Enter" && event.repeat) event.preventDefault();
            }}
          >
            <li>
              <button
                type="button"
                disabled={Boolean(busy) || data?.remote_only}
                data-host={LOCAL}
                aria-disabled={current === LOCAL}
                onClick={() => void pick(LOCAL)}
                className={row}
              >
                <EnvironmentIcon name="" fallback="laptop" className="size-4 shrink-0" />
                <span className="min-w-0 flex-1 truncate">{t("This computer")}</span>
                {current === LOCAL && <span className="text-xs text-secondary">This session</span>}
                {!data?.remote_only && data?.default_environment === LOCAL && (
                  <Badge tone="neutral" size="sm">
                    {t("Default")}
                  </Badge>
                )}
              </button>
            </li>
            {data &&
              startable(data).map((host) => {
                const status = hostStatus(host, data.checked !== null);
                return (
                  <li key={host.id}>
                    <button
                      type="button"
                      data-host={host.name ?? host.id}
                      data-saved={host.saved ? host.id : undefined}
                      disabled={Boolean(busy) || (!current && (asking || view.isError || !host.online))}
                      aria-disabled={asking || view.isError || !host.online || current === host.name}
                      title={status.detail}
                      onClick={() => {
                        if (!asking && !view.isError && host.online) void pick(host.name ?? host.id);
                      }}
                      className={row}
                    >
                      <EnvironmentIcon name={host.icon} fallback="desktop" className="size-4 shrink-0" />
                      <span className="min-w-0 flex-1 truncate">{host.label}</span>
                      {host.is_default && (
                        <Badge tone="neutral" size="sm">
                          {t("Default")}
                        </Badge>
                      )}
                      <span className="text-xs text-secondary">
                        {current === host.name ? "This session" : busy === host.name ? "Working…" : status.label}
                      </span>
                    </button>
                  </li>
                );
              })}
            {data && (data.balancing || data.default_environment === AUTO) && (
              <li>
                <button type="button" disabled={Boolean(busy)} onClick={() => void pick(AUTO)} className={row}>
                  <EnvironmentIcon name="cloud" fallback="cloud" className="size-4 shrink-0" />
                  <span className="min-w-0 flex-1 truncate">Least busy computer</span>
                  <span className="text-xs text-secondary">{busy === AUTO ? "Asking…" : "Load balancing"}</span>
                </button>
              </li>
            )}
            {current === LOCAL && (
              <li>
                <button
                  type="button"
                  className={row}
                  disabled={!!busy || asking}
                  onClick={() => {
                    setName("");
                    setError("");
                  }}
                >
                  Add environment
                </button>
              </li>
            )}
          </ul>
          {armed && (
            <p role="status" className="mt-2 text-sm">
              Press D again to forget {armed}. Any other key keeps it.
            </p>
          )}
          <div className="mt-3 flex items-center justify-end gap-2">
            {asking && (
              <span role="status" className="mr-auto text-xs text-secondary">
                Asking your computers…
              </span>
            )}
            {manage && (
              <Button variant="ghost" onClick={manage}>
                Manage environments
              </Button>
            )}
            <Button variant="ghost" onClick={close}>
              {t("Cancel")}
            </Button>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
