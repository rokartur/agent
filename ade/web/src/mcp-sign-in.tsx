import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { invoke } from "@tauri-apps/api/core";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { ComposerBanner } from "./composer-banner";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

type Status = { shareable: boolean; shared: boolean; clientId: string | null; hasSecret: boolean; dismissed: boolean };

export function McpSignIn({ name, url }: { name: string; url: string }) {
  const t = useTranslation();
  const client = useQueryClient();
  const key = ["mcp-oauth", name, url];
  const send = (action: string, data: Record<string, unknown> = {}) =>
    invoke<Status>("mcp_oauth", { input: { action, name, url, ...data } });
  const status = useQuery({ queryKey: key, queryFn: () => send("read"), retry: false });
  const [dialog, setDialog] = useState(false);
  const [clientId, setClientId] = useState("");
  const [variable, setVariable] = useState("");
  const [waiting, setWaiting] = useState(false);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const active = useRef<string | null>(null);
  const redirect = useRef<HTMLInputElement>(null);
  const cancel = () => {
    const id = active.current;
    active.current = null;
    if (id) void invoke("mcp_oauth", { input: { action: "cancel", id } }).catch(() => {});
  };
  useEffect(() => () => cancel(), []);
  const close = () => {
    cancel();
    setWaiting(false);
    setDialog(false);
    setError("");
  };
  const start = async () => {
    const id = crypto.randomUUID();
    active.current = id;
    setWaiting(true);
    setError("");
    try {
      await send("start", { id });
      await client.invalidateQueries({ queryKey: ["tool-settings"] });
      await client.invalidateQueries({ queryKey: ["mcp-sign-in-requests"] });
      if (active.current === id) close();
    } catch {
      if (active.current === id)
        setError(t("Sign-in failed. Check the client settings and the Agent version, then start again."));
    } finally {
      if (active.current === id) {
        active.current = null;
        setWaiting(false);
      }
    }
  };
  const update = async (action: string, data: Record<string, unknown>) => {
    setSaving(true);
    setError("");
    try {
      await send(action, data);
      if (action === "finish") return;
      setVariable("");
      await status.refetch();
      await client.invalidateQueries({ queryKey: ["tool-settings"] });
      await client.invalidateQueries({ queryKey: ["mcp-sign-in-requests"] });
      if (action === "dismiss") close();
    } catch (failure) {
      setError(action === "finish" ? t("Check the redirect URL and try again.") : String(failure));
    } finally {
      setSaving(false);
    }
  };
  return (
    <>
      <Button
        size="sm"
        variant={status.data?.dismissed ? "ghost" : "secondary"}
        onClick={() => {
          setClientId(status.data?.clientId ?? "");
          setVariable("");
          setDialog(true);
        }}
      >
        {status.data?.dismissed ? t("OAuth settings") : t("Sign in")}
      </Button>
      {dialog && (
        <Dialog
          open
          onOpenChange={(open) => {
            if (!open) close();
          }}
        >
          <DialogPopup className="w-[min(96vw,34rem)]">
            <DialogHeader title={t("Sign in to {name}", { name })} description={url} />
            <DialogBody>
              <div className="flex flex-col gap-3 text-sm">
                {error && (
                  <p role="alert" className="text-danger">
                    {error}
                  </p>
                )}
                {waiting ? (
                  <form
                    className="flex flex-col gap-3"
                    onSubmit={(event) => {
                      event.preventDefault();
                      const value = redirect.current?.value.trim();
                      if (value && active.current) {
                        void update("finish", { id: active.current, redirect: value });
                        if (redirect.current) redirect.current.value = "";
                      }
                    }}
                  >
                    <p>
                      {t(
                        "Finish sign-in in your browser. If the browser cannot return to this device, paste its full loopback redirect URL here.",
                      )}
                    </p>
                    <Input
                      ref={redirect}
                      type="password"
                      autoComplete="off"
                      label={t("Redirect URL")}
                      placeholder="http://127.0.0.1:…/callback?…"
                      required
                    />
                    <Button type="submit" disabled={saving}>
                      {t("Finish sign-in")}
                    </Button>
                  </form>
                ) : (
                  <>
                    <p>
                      {t(
                        "Agent opens the authorization page and keeps this login on this device. Sign in only if you trust this server.",
                      )}
                    </p>
                    <details>
                      <summary>{t("OAuth client")}</summary>
                      <div className="mt-2 flex flex-col gap-2">
                        <Input
                          label={t("Client ID")}
                          value={clientId}
                          onChange={(event) => setClientId(event.target.value)}
                          autoComplete="off"
                        />

                        <Input
                          label={t("Client secret environment variable")}
                          placeholder="MCP_CLIENT_SECRET"
                          value={variable}
                          onChange={(event) => setVariable(event.target.value)}
                          autoComplete="off"
                        />

                        <p className="text-xs text-muted">
                          {t(
                            "Enter the variable name only. Agent reads it when you sign in. Clear both fields to use automatic registration.",
                          )}
                        </p>
                        {status.data?.shareable && (
                          <>
                            <p className="text-xs text-muted">
                              {t(
                                "Share this public client ID and server URL with new local Claude Code and Codex threads in trusted projects. Each agent handles its own sign-in.",
                              )}
                            </p>
                            <Button
                              variant="secondary"
                              disabled={saving}
                              onClick={() =>
                                void update("share", { clientId: status.data?.clientId, enabled: !status.data?.shared })
                              }
                            >
                              {status.data.shared
                                ? t("Stop sharing with Claude and Codex")
                                : t("Share with Claude and Codex")}
                            </Button>
                          </>
                        )}
                        {status.data?.hasSecret && (
                          <p className="text-xs text-muted">
                            {t("Saving replaces the configured secret. Leaving the variable blank removes it.")}
                          </p>
                        )}
                        <Button
                          variant="secondary"
                          disabled={saving}
                          onClick={() => void update("configure", { clientId, variable })}
                        >
                          {t("Save OAuth client")}
                        </Button>
                      </div>
                    </details>
                    <div className="flex flex-wrap gap-2">
                      <Button disabled={saving || !status.data} onClick={() => void start()}>
                        {t("Sign in")}
                      </Button>
                      <Button
                        variant="ghost"
                        disabled={saving || !status.data}
                        onClick={() => void update("dismiss", { dismissed: !status.data?.dismissed })}
                      >
                        {status.data?.dismissed ? t("Show sign-in") : t("Dismiss sign-in")}
                      </Button>
                    </div>
                  </>
                )}
                <Button variant="ghost" onClick={close}>
                  {t("Cancel")}
                </Button>
              </div>
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
    </>
  );
}

export function McpSignInCard({ session }: { session: string }) {
  const t = useTranslation();
  const requests = useQuery({
    queryKey: ["mcp-sign-in-requests", session],
    queryFn: () => invoke<{ name: string; url: string }[]>("mcp_oauth", { input: { action: "requests", id: session } }),
    retry: false,
    staleTime: 15000,
  });
  const server = requests.data?.[0];
  if (!server) return null;
  return (
    <ComposerBanner
      icon={<Icon name="plug" className="size-3" />}
      title={t("{name} needs a login", { name: server.name })}
      description={`${server.url} · ${t("Sign in to use these tools, then reconnect the agent.")}`}
      actions={<McpSignIn key={JSON.stringify(server)} {...server} />}
    />
  );
}
