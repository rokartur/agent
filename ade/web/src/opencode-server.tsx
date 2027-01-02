import { SecretSource } from "./secret-provider";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { msg, useTranslation } from "./internationalization";
import type { TerminalCommand } from "./providers";

type Connection = { transport: string; url: string; configured: boolean; background: boolean | null };
const transports = [
  { value: "acp", label: msg("CLI over ACP") },
  { value: "managed", label: msg("Managed local server") },
  { value: "external", label: msg("Server URL") },
];
const labs = [
  { value: "default", label: msg("Use OpenCode settings") },
  { value: "on", label: msg("On") },
  { value: "off", label: msg("Off") },
];

export function OpenCodeServer({ locked, onUpdate }: { locked: boolean; onUpdate: (cmd: TerminalCommand) => void }) {
  const t = useTranslation();
  const client = useQueryClient();
  const queryKey = ["opencode-connection"];
  const current = useQuery({ queryKey, queryFn: () => invoke<Connection>("provider_opencode") });
  const [draft, setDraft] = useState<Connection>();
  const [password, setPassword] = useState<string>();
  const [confirm, setConfirm] = useState(false);
  const save = useMutation({
    mutationFn: ({ transport, url, background }: Connection) =>
      invoke<Connection>("provider_opencode", { value: { transport, url, background, password: password?.trim() } }),
    onSuccess: (value) => {
      client.setQueryData(queryKey, value);
      setDraft(undefined);
      setPassword(undefined);
      for (const key of ["providers", "agents-on-path", "provider-status"])
        void client.invalidateQueries({ queryKey: [key] });
    },
  });
  const install = useMutation({
    mutationFn: () => invoke<TerminalCommand>("provider_opencode_update", { confirmed: true }),
    onSuccess: (command) => {
      setConfirm(false);
      onUpdate(command);
    },
  });
  const form = draft ?? current.data;
  if (current.error)
    return (
      <p role="alert" className="text-sm break-words text-danger">
        {String(current.error)}
      </p>
    );
  if (!form) return null;
  const edit = (change: Partial<Connection>) => {
    setConfirm(false);
    save.reset();
    setDraft({ ...form, ...change });
  };
  const reference = password?.trim();
  const valid = !reference || /^(?:keychain:|op:\/\/)\S/.test(reference);
  const external = form.transport === "external";
  return (
    <section aria-label={t("OpenCode connection")} className="space-y-3 border-t py-3">
      <h3 className="text-sm font-medium">{t("OpenCode connection")}</h3>
      <fieldset disabled={locked || save.isPending || install.isPending} className="flex flex-col gap-3">
        <SelectRoot
          label={t("Transport")}
          options={transports.map(({ value, label }) => ({ value, label: t(label) }))}
          value={form.transport}
          onValueChange={(transport) => {
            edit({ transport, url: "", configured: false });
            setPassword("");
          }}
        >
          <SelectControl>
            <SelectTrigger className="w-auto gap-1 px-2" aria-label={t("OpenCode transport")} />
            <SelectPopup />
          </SelectControl>
        </SelectRoot>
        {form.transport !== "acp" && (
          <>
            <p className="text-xs text-muted">
              {t(
                "Requires Node.js 22+ and OpenCode 2.0.18+ or 1.14.19+ with limited support. Existing ACP conversations stay on the CLI until a portable restart.",
              )}
            </p>
            {external && (
              <Input
                label={t("Server URL")}
                value={form.url}
                placeholder="https://opencode.example.com"
                onChange={(event) => {
                  edit({ url: event.target.value, configured: false });
                  setPassword("");
                }}
              />
            )}
            <Input
              label={t("Server password reference")}
              autoComplete="off"
              maxLength={512}
              placeholder={
                form.configured ? t("Configured · leave unchanged") : t("keychain:service or op://vault/item/field")
              }
              value={password ?? ""}
              onChange={(event) => {
                edit({});
                setPassword(event.target.value);
              }}
            />
            <SecretSource
              value={password ?? ""}
              set={(value) => {
                edit({});
                setPassword(value);
              }}
              onlyReferences
            />
            {form.configured && password === undefined && (
              <Button
                variant="secondary"
                onClick={() => {
                  edit({});
                  setPassword("");
                }}
              >
                {t("Remove password reference")}
              </Button>
            )}
            {!valid && <p role="alert">{t("Use a secret reference. Do not paste the password.")}</p>}
            <p className="text-xs text-muted">
              {external
                ? t(
                    "Only this server’s reference is used. Setting a different URL clears it. External servers manage their own compaction policy.",
                  )
                : t("If no reference is set, the managed server uses the local password or a generated one.")}
            </p>
            {!external && (
              <SelectRoot
                label={t("Labs · Background compaction")}
                options={labs.map(({ value, label }) => ({ value, label: t(label) }))}
                value={form.background === null ? "default" : form.background ? "on" : "off"}
                onValueChange={(value) => edit({ background: value === "default" ? null : value === "on" })}
              >
                <SelectControl>
                  <SelectTrigger className="w-auto gap-1 px-2" aria-label={t("Background compaction")} />
                  <SelectPopup />
                </SelectControl>
              </SelectRoot>
            )}
            {!external && (
              <p className="text-xs text-muted">
                {t("Background compaction requires OpenCode 2.3.1 or later. Send /compact to compact now.")}
              </p>
            )}
          </>
        )}
        <div className="flex flex-wrap gap-2">
          <Button disabled={!draft || !valid || (external && !form.url.trim())} onClick={() => save.mutate(form)}>
            {t("Save connection")}
          </Button>
          {!draft && form.transport !== "acp" && (
            <Button variant="secondary" onClick={() => setConfirm(!confirm)}>
              {confirm ? t("Cancel") : t("Update local service")}
            </Button>
          )}
        </div>
        {confirm && (
          <>
            <p>
              {t(
                "Update the installed npm major version and restart the matching local service? Active service turns and terminals may stop. Remote servers are excluded.",
              )}
            </p>
            <Button onClick={() => install.mutate()}>{t("Update and restart")}</Button>
          </>
        )}
        {save.isSuccess && !draft && <p role="status">{t("Connection saved.")}</p>}
        {(save.error || install.error) && <p role="alert">{String(save.error ?? install.error)}</p>}
      </fieldset>
    </section>
  );
}
