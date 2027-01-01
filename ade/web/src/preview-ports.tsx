import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Dialog, DialogHeader, DialogPopup, DialogBody } from "@rokartur/ui/dialog";
import { useTranslation } from "./internationalization";

type Port = { port: number; local: number };
type Ports = { reason: string | null; items: Port[] };
const endpoint = (id: string, action: "start" | "list" | "stop", port?: number) =>
  invoke<Ports>("browser_forward", { id, action, port });
const forwarded = (id?: string) => ["preview-ports", id] as const;
export function usePreviewPorts(id: string | undefined, enabled: boolean) {
  return useQuery({
    queryKey: forwarded(id),
    queryFn: () => endpoint(id!, "list"),
    enabled: !!id && enabled,
    retry: false,
    staleTime: 0,
  });
}

/** Keep the path on the page the user selected. Never accept credentials or redirect to another host. */
export function loopbackLink(raw: string) {
  try {
    const url = new URL(raw);
    if (
      !["http:", "https:"].includes(url.protocol) ||
      !["localhost", "127.0.0.1", "[::1]"].includes(url.hostname) ||
      url.username ||
      url.password
    )
      return null;
    const port = Number(url.port || (url.protocol === "https:" ? 443 : 80));
    return port > 0 ? { port, url } : null;
  } catch {
    return null;
  }
}

export function ForwardedPorts({
  id,
  host,
  url,
  open,
  close,
}: {
  id: string;
  host: string;
  url?: string;
  open: (url: string) => void;
  close: () => void;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const state = usePreviewPorts(id, true);
  const initial = url ? loopbackLink(url) : null;
  const [value, setValue] = useState(initial ? String(initial.port) : "");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const port = Number(value);
  const show = (item: Port) => {
    const target = initial?.port === item.port ? new URL(initial.url) : new URL("http://127.0.0.1/");
    target.hostname = "127.0.0.1";
    target.port = String(item.local);
    close();
    open(target.href);
  };
  const change = async (action: "start" | "stop", number: number) => {
    if (busy) return;
    setBusy(true);
    setProblem("");
    try {
      await client.cancelQueries({ queryKey: forwarded(id) });
      const result = await endpoint(id, action, number);
      client.setQueryData(forwarded(id), result);
      void client.invalidateQueries({ queryKey: ["browser-servers", id] });
      const item = result.items.find((entry) => entry.port === number);
      if (action === "start" && item) show(item);
    } catch (error) {
      setProblem(String(error));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      open
      onOpenChange={(shown) => {
        if (!shown && !busy) close();
      }}
    >
      <DialogPopup>
        <DialogHeader
          title={t("Forwarded ports")}
          description={t(
            "Preview a web server running on {host}. The local port is accessible to other apps on this computer until you stop it or close this window.",
            { host },
          )}
        />
        <DialogBody>
          {state.isLoading ? (
            <p role="status">{t("Checking the SSH route…")}</p>
          ) : state.isError ? (
            <p role="alert">{t("This device cannot forward ports.")}</p>
          ) : state.data?.reason ? (
            <p role="status">{state.data.reason}</p>
          ) : (
            <>
              <form
                className="flex items-end gap-2"
                onSubmit={(event) => {
                  event.preventDefault();
                  void change("start", port);
                }}
              >
                <div className="flex-1 text-sm">
                  <Input
                    label={t("Remote port")}
                    type="number"
                    min={1}
                    max={65535}
                    step={1}
                    required
                    value={value}
                    onChange={(event) => setValue(event.target.value)}
                    disabled={busy}
                  />
                </div>
                <Button type="submit" disabled={busy || !Number.isInteger(port) || port < 1 || port > 65535}>
                  {t("Forward and open")}
                </Button>
              </form>
              {state.data?.items.map((item) => (
                <div key={item.port} className="mt-3 flex items-center gap-2">
                  <span className="flex-1 text-sm">
                    :{item.port} → 127.0.0.1:{item.local}
                  </span>
                  <Button size="sm" variant="secondary" disabled={busy} onClick={() => show(item)}>
                    {t("Open")}
                  </Button>
                  <Button size="sm" variant="ghost" disabled={busy} onClick={() => void change("stop", item.port)}>
                    {t("Stop")}
                  </Button>
                </div>
              ))}
            </>
          )}
          {problem && (
            <p role="alert" className="mt-3 text-sm break-words text-danger">
              {problem}
            </p>
          )}
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
