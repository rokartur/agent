// The owner can stop a device's shell here without also revoking its access to sessions.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { Confirm } from "./client-access-views";
import { useTranslation } from "./internationalization";
import type { MobileTerminalsView, MobileTerminalRow } from "./mobile-terminal-bindings";

const key = ["mobile-terminals"] as const;
type Target = MobileTerminalRow | "all";

export function PairedTerminals() {
  const t = useTranslation();
  const client = useQueryClient();
  const [target, setTarget] = useState<Target | null>(null);
  const [eventError, setEventError] = useState(false);
  const query = useQuery({
    queryKey: key,
    queryFn: () => invoke<MobileTerminalsView>("mobile_terminal_view"),
    refetchInterval: eventError ? 5000 : false,
    gcTime: 0,
  });
  useEffect(() => {
    let live = true;
    const refresh = () => void client.invalidateQueries({ queryKey: key });
    const stop = listen("mobile-terminals", refresh);
    void stop.then(
      () => {
        if (live) refresh();
      },
      () => {
        if (live) setEventError(true);
      },
    );
    return () => {
      live = false;
      void stop.then(
        (unlisten) => unlisten(),
        () => {},
      );
    };
  }, [client]);
  const end = useMutation({
    mutationFn: (selection: Target) =>
      selection === "all"
        ? invoke<MobileTerminalsView>("mobile_terminal_end_all")
        : invoke<MobileTerminalsView>("mobile_terminal_end", { terminal: selection.terminal }),
    onSuccess: () => setTarget(null),
    onSettled: () => client.invalidateQueries({ queryKey: key }),
  });
  const choose = (row: Target | null) => {
    if (end.isPending) return;
    end.reset();
    setTarget(row);
  };
  if (query.isPending) return <p role="status">{t("Reading device terminals…")}</p>;
  if (query.isError)
    return (
      <p role="alert" className="text-sm text-danger">
        {t("Could not list device terminals.")}{" "}
        <Button size="sm" variant="secondary" onClick={() => void query.refetch()}>
          {t("Retry")}
        </Button>
      </p>
    );
  const { terminals, idle_minutes } = query.data;
  return (
    <section aria-label={t("Device terminals")} className="grid gap-2">
      <div className="flex items-center justify-between gap-2">
        <h3 className="text-sm font-semibold">{t("Device terminals ({count})", { count: terminals.length })}</h3>
        {terminals.length > 1 && (
          <Button size="sm" variant="secondary" onClick={() => choose("all")}>
            {t("End all terminals")}
          </Button>
        )}
      </div>
      <p className="text-sm text-secondary">
        {t("Idle shells close after {minutes} minutes.", { minutes: idle_minutes })}
      </p>
      {terminals.map((row) => (
        <div key={row.terminal} className="flex items-center gap-2">
          <div className="min-w-0 flex-1 text-sm break-words">
            <p>
              {row.device} · {row.label}
            </p>
            <p className="text-secondary">
              {row.title || row.folder} · {row.running ? t("Running") : row.how}
            </p>
          </div>
          <Button size="sm" variant="secondary" onClick={() => choose(row)}>
            {t(row.running ? "End terminal" : "Dismiss")}
          </Button>
        </div>
      ))}
      {target && (
        <Dialog
          open
          onOpenChange={(shown) => {
            if (!shown) choose(null);
          }}
        >
          <DialogPopup>
            <DialogHeader
              title={target === "all" ? t("End all device terminals?") : target.label + " · " + target.device}
            />
            <DialogBody>
              <Confirm
                danger
                busy={end.isPending}
                error={end.isError ? String(end.error) : ""}
                note={
                  target === "all" || target.running
                    ? "This stops the shell and may lose unsaved work. The devices stay paired."
                    : "This removes the saved terminal output. The device stays paired."
                }
                action={t(target === "all" ? "End all terminals" : target.running ? "End terminal" : "Dismiss")}
                onConfirm={() => end.mutate(target)}
                onCancel={() => choose(null)}
              />
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
    </section>
  );
}
