import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { ManagedBy } from "./managed-policy";
import { msg, useTranslation } from "./internationalization";
import type { SettingsSectionDefinition } from "./settings-sections";

type Settings = { enabled: boolean; locked: boolean; mode: string };
const call = (action: string, fields: Record<string, string> = {}) =>
  invoke<Settings>("secret_provider", { request: { action, ...fields } });
let current: Settings | undefined;
export async function secretSettingsSection(): Promise<SettingsSectionDefinition[]> {
  current = await call("read").catch(() => undefined);
  if (!current?.enabled) return [];
  return [
    {
      id: "secrets",
      group: "connections",
      scope: "device",
      icon: "key-round",
      after: "access",
      title: msg("Secrets"),
      search: [
        {
          id: "secret-providers",
          title: msg("Secret providers"),
          searchTerms: ["1Password", "op://", "Service Account", "Connect"],
        },
        { id: "secret-providers-add", title: msg("Add secret provider"), searchTerms: ["1Password CLI"] },
      ],
      render: () => <Secrets />,
    },
  ];
}
const options = [
  ["desktop", "1Password CLI", msg("Unlock the desktop app and enable CLI integration.")],
  ["service", "Service Account", msg("Set OP_SERVICE_ACCOUNT_TOKEN in the environment that starts Agent.")],
  [
    "connect",
    "1Password Connect",
    msg("Set OP_CONNECT_HOST and OP_CONNECT_TOKEN in the environment that starts Agent."),
  ],
] as const;
function Secrets() {
  const t = useTranslation();
  const [active, setActive] = useState(current?.mode ?? "");
  const [selected, select] = useState(active || "desktop");
  const [reference, setReference] = useState("");
  const [pending, setPending] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [error, setError] = useState("");
  const client = useQueryClient();
  async function update(remove: boolean) {
    setPending(true);
    setError("");
    try {
      current = await call(remove ? "remove" : "save", remove ? {} : { mode: selected });
      setActive(current.mode);
      setReference("");
      setConfirm(false);
      await Promise.all(
        [
          "text-generators",
          "providers",
          "provider-status",
          "grok-connection",
          "opencode-connection",
          "forge-settings",
        ].map((k) => client.invalidateQueries({ queryKey: [k] })),
      );
    } catch (e) {
      setError(String(e));
    } finally {
      setPending(false);
    }
  }
  return (
    <section id="secret-providers" className="space-y-3">
      <h2 className="text-sm font-medium">1Password</h2>
      <p className="text-xs text-secondary">
        {t(
          "Install the 1Password CLI on this device. All three connections use op. Agent saves the connection type and references. Keep service tokens outside Agent.",
        )}
      </p>
      {current?.locked ? (
        <ManagedBy />
      ) : (
        <>
          <fieldset disabled={pending} className="space-y-2" id="secret-providers-add">
            <legend className="text-sm font-medium">{t("Connection on this device")}</legend>
            {options.map(([id, label, description]) => (
              <label key={id} className="flex items-start gap-2 text-sm">
                <input
                  type="radio"
                  name="onepassword"
                  value={id}
                  checked={selected === id}
                  className="mt-0.5 size-4 shrink-0 appearance-none rounded-full border border-foreground/55 bg-background transition-[border-width,border-color] checked:border-[5px] checked:border-control-on checked:bg-control-glyph"
                  onChange={() => {
                    select(id);
                    setConfirm(false);
                  }}
                />
                <span>
                  {label}
                  <span className="block text-xs text-secondary">{t(description)}</span>
                </span>
              </label>
            ))}
            <div className="flex gap-2">
              <Button size="sm" disabled={active === selected} onClick={() => void update(false)}>
                {active ? t("Save connection") : t("Add {name}", { name: "1Password" })}
              </Button>
              {active && (
                <Button size="sm" variant="ghost" onClick={() => setConfirm(true)}>
                  {t("Remove {name}", { name: "1Password" })}
                </Button>
              )}
            </div>
            {confirm && (
              <div className="space-y-2">
                <p role="alert">
                  {t(
                    "Clear 1Password references from device agent variables, accounts, text generators, source control and issue trackers? Vault items, project overrides and existing threads stay unchanged.",
                  )}
                </p>
                <Button size="sm" onClick={() => void update(true)}>
                  {t("Remove and clear references")}
                </Button>
                <Button size="sm" variant="ghost" onClick={() => setConfirm(false)}>
                  {t("Cancel")}
                </Button>
              </div>
            )}
          </fieldset>
          {active && (
            <div className="space-y-2" key={active}>
              <p role="status">
                {t("Active connection")} · {options.find(([id]) => id === active)?.[1]}
              </p>
              <Input
                label={t("1Password reference")}
                placeholder="op://vault/item/field"
                autoComplete="off"
                spellCheck={false}
                value={reference}
                onChange={(event) => setReference(event.target.value)}
              />
              <Verify key={reference} value={reference} />
            </div>
          )}
          {error && <p role="alert">{error}</p>}
        </>
      )}
    </section>
  );
}
function Verify({ value }: { value: string }) {
  const t = useTranslation();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [passed, setPassed] = useState(false);
  async function perform(action: "check" | "unlock") {
    setPending(true);
    setPassed(false);
    setError("");
    try {
      await call(action, action === "check" ? { reference: value } : {});
      setPassed(action === "check");
    } catch (e) {
      setError(String(e));
    } finally {
      setPending(false);
    }
  }
  return (
    <div className="flex flex-wrap items-center gap-2 text-xs">
      <Button
        type="button"
        variant="secondary"
        size="sm"
        disabled={!value.startsWith("op://") || pending}
        onClick={() => void perform("check")}
      >
        {pending ? t("Checking…") : t("Check reference")}
      </Button>
      {passed && <span role="status">{t("Reference verified")}</span>}
      {error && <span role="alert">{error}</span>}
      {error && current?.mode === "desktop" && (
        <Button type="button" variant="ghost" size="sm" onClick={() => void perform("unlock")}>
          {t("Open 1Password to unlock")}
        </Button>
      )}
    </div>
  );
}
export function SecretSource({
  value,
  set,
  disabled = false,
  onlyReferences = false,
}: {
  value: string;
  set: (value: string) => void;
  disabled?: boolean;
  onlyReferences?: boolean;
}) {
  const t = useTranslation();
  if (!current?.enabled || !current.mode || current.locked) return null;
  const reference = value.startsWith("op://");
  return (
    <div className="flex flex-wrap items-center gap-2 pt-1">
      <Button type="button" variant="ghost" size="sm" disabled={disabled} onClick={() => set(reference ? "" : "op://")}>
        {reference ? (onlyReferences ? t("Use Keychain") : t("Use value")) : t("Use 1Password")}
      </Button>
      {reference && !disabled && <Verify key={value} value={value} />}
    </div>
  );
}
