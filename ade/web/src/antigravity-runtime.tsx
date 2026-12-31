import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { useTranslation } from "./internationalization";

type Status = { version: string | null; pathAvailable: boolean };
type Change = "install" | "remove";
const queryKey = ["managed-runtime", "antigravity"];
function runtime(action: "status" | Change) {
  return invoke<Status>("provider_antigravity_runtime", { action, confirmed: action !== "status" });
}

export function AntigravityRuntime({ enabled, locked }: { enabled: boolean; locked: boolean }) {
  const t = useTranslation();
  const client = useQueryClient();
  const status = useQuery({ queryKey, queryFn: () => runtime("status") });
  const [confirm, setConfirm] = useState<Change | null>(null);
  const change = useMutation({
    mutationFn: (action: Change) => runtime(action),
    onSuccess: async (data) => {
      setConfirm(null);
      client.setQueryData(queryKey, data);
      await client.invalidateQueries({ queryKey: ["providers"] });
      await client.invalidateQueries({ queryKey: ["provider-status", "antigravity"] });
    },
  });
  const version = status.data?.version;
  const remove = !!version;
  const disabled = locked || !status.data || change.isPending || remove === enabled;
  const close = () => {
    if (!change.isPending) {
      setConfirm(null);
      change.reset();
    }
  };
  return (
    <section className="flex flex-col items-start gap-2 border-t py-3" aria-label="Antigravity runtime">
      <h3 className="text-sm font-medium">Antigravity runtime</h3>
      {status.error && <p role="alert">{String(status.error)}</p>}
      {version && (
        <p role="status" className="text-sm">
          Managed runtime {version}
        </p>
      )}
      <p className="text-xs text-muted">
        {status.data?.pathAvailable
          ? "The agy command on PATH takes priority."
          : "Agent can download the official CLI from Google. Allow at least 1.25 GiB of free space."}
      </p>
      {remove && enabled && (
        <p className="text-xs text-muted">Finish running turns and disable Antigravity before removal.</p>
      )}
      <Button
        size="sm"
        variant="secondary"
        disabled={disabled}
        onClick={() => setConfirm(remove ? "remove" : "install")}
      >
        {remove ? "Remove downloaded runtime" : "Install managed runtime"}
      </Button>
      {confirm && (
        <Dialog
          open
          onOpenChange={(shown) => {
            if (!shown) close();
          }}
        >
          <DialogPopup>
            <DialogHeader
              title={confirm === "remove" ? "Remove the shared runtime?" : "Install Antigravity?"}
              description={
                confirm === "remove"
                  ? "All Antigravity accounts on this device share this runtime. Your credentials, conversations and other CLI installations will remain."
                  : "Agent will download the official CLI from Google, verify its SHA-512 checksum and install it for all Antigravity accounts on this device."
              }
            />
            <DialogBody>
              {change.error && (
                <p role="alert" className="text-sm text-danger">
                  {String(change.error)}
                </p>
              )}
              {change.isPending && (
                <p role="status">{confirm === "install" ? "Downloading and verifying…" : "Removing runtime…"}</p>
              )}
              <div className="flex justify-end gap-2">
                <Button variant="secondary" disabled={change.isPending} onClick={close}>
                  {t("Cancel")}
                </Button>
                <Button
                  variant="primary"
                  disabled={disabled || remove !== (confirm === "remove")}
                  onClick={() => change.mutate(confirm)}
                >
                  {confirm === "remove" ? "Remove runtime" : "Download and install"}
                </Button>
              </div>
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
    </section>
  );
}
