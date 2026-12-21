// The `/env` window: where the next session starts. It lists this computer and the computers of the tailnet as the
// last refresh left them, asks again once, and starts a session with the command Rust builds for the picked one.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { EnvironmentIcon } from "./environment-icons";
import {
  AUTO,
  LOCAL,
  environmentLaunch,
  environmentPlace,
  environmentsRefresh,
  environmentsView,
} from "./environment-ipc";
import { hostStatus, startable } from "./environment-model";
import { ENVIRONMENTS_QUERY } from "./environment-page";

export function EnvironmentPicker({
  cwd,
  start,
  manage,
  close,
}: {
  /** The folder the session starts in, which load balancing weighs. */
  cwd: string;
  start: (command: string[], environment: string) => void | Promise<void>;
  /** Opens the environments page, when the window can. */
  manage?: () => void;
  close: () => void;
}) {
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

  const pick = async (id: string) => {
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
    <Dialog open onOpenChange={(shown) => !shown && !busy && close()}>
      <DialogPopup className="w-[32rem] max-w-[94vw]">
        <DialogHeader title="Start a session on" description="Sessions reach your other computers over your tailnet." />
        <DialogBody>
          {error && (
            <p role="alert" className="mb-2 text-sm text-danger">
              {error}
            </p>
          )}
          <ul aria-label="Environments" className="grid gap-1">
            <li>
              <button type="button" disabled={Boolean(busy)} onClick={() => void pick(LOCAL)} className={row}>
                <EnvironmentIcon name="" fallback="laptop" className="size-4 shrink-0" />
                <span className="min-w-0 flex-1 truncate">This computer</span>
                {data?.default_environment === LOCAL && (
                  <Badge tone="neutral" size="sm">
                    Default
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
                      disabled={Boolean(busy) || !host.online}
                      title={status.detail}
                      onClick={() => void pick(host.name ?? host.id)}
                      className={row}
                    >
                      <EnvironmentIcon name={host.icon} fallback="desktop" className="size-4 shrink-0" />
                      <span className="min-w-0 flex-1 truncate">{host.label}</span>
                      {host.is_default && (
                        <Badge tone="neutral" size="sm">
                          Default
                        </Badge>
                      )}
                      <span className="text-xs text-secondary">{busy === host.name ? "Starting…" : status.label}</span>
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
          </ul>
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
              Cancel
            </Button>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
