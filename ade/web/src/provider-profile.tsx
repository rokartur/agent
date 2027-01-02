import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { useTranslation } from "./internationalization";

type Profile = {
  binaryPath: string;
  customModels?: string[];
  homePath: string;
  shadowHomePath: string;
  launchArgs: string[];
  preset: string;
  autoCompactWindow: number | null;
  idleCompaction: string;
  detectChrome?: boolean;
};
export type ProviderProfileView = { profile: Profile; problem: string | null };
type Props = { id: string; account: string; locked: boolean; launchLocked?: boolean };
const key = (id: string, account: string) => ["provider-profile", id, account];

/** The tokens typed: null for the provider's default, undefined for what the provider would not take. */
export function compactTokens(text: string): number | null | undefined {
  const typed = text.trim();
  if (!typed) return null;
  const tokens = /^\d+$/.test(typed) ? Number(typed) : 0;
  return tokens >= 100_000 && tokens <= 1_000_000 ? tokens : undefined;
}

export function ProviderProfile(props: Props) {
  const { id, account } = props;
  const query = useQuery({
    queryKey: key(id, account),
    queryFn: () => invoke<ProviderProfileView>("provider_profile", { id, account }),
    retry: false,
  });
  if (query.error) return <p role="alert">{String(query.error)}</p>;
  if (!query.data) return null;
  return <ProfileForm {...props} view={query.data} />;
}

function ProfileForm({ id, account, locked, launchLocked, view }: Props & { view: ProviderProfileView }) {
  const t = useTranslation();
  const client = useQueryClient();
  const [profile, setProfile] = useState(view.profile);
  const [compact, setCompact] = useState(String(profile.autoCompactWindow ?? ""));
  const [args, setArgs] = useState(profile.launchArgs.join("\n"));
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [saved, setSaved] = useState(false);
  const binaryOnly = id === "muse" || id === "kiro" || id === "fx";
  const pi = id === "pi";
  const codex = id === "codex";
  function edit(change: Partial<Profile>) {
    setProfile((prev) => ({ ...prev, ...change }));
    setError("");
    setSaved(false);
  }
  async function save() {
    if (locked || pending) return;
    setSaved(false);
    const autoCompactWindow = compactTokens(compact);
    if (autoCompactWindow === undefined) return setError(t("Choose 100,000 to 1,000,000 tokens."));
    setPending(true);
    setError("");
    try {
      const result = await invoke<ProviderProfileView>("provider_save_profile", {
        id,
        account,
        value: {
          ...profile,
          autoCompactWindow,
          customModels: profile.customModels?.map((s) => s.trim()).filter(Boolean),
          launchArgs: args.split("\n").filter(Boolean),
        },
      });
      client.setQueryData(key(id, account), result);
      setProfile(result.profile);
      setCompact(String(result.profile.autoCompactWindow ?? ""));
      setArgs(result.profile.launchArgs.join("\n"));
      await Promise.all([
        client.invalidateQueries({ queryKey: ["providers"] }),
        client.invalidateQueries({ queryKey: ["provider-status", id, account] }),
      ]);
      setSaved(!result.problem);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setPending(false);
    }
  }
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <fieldset disabled={locked || pending} className="flex min-w-0 flex-col gap-3 border-t py-3">
        <legend className="text-sm font-medium">
          {t("Manual configuration")} · {account || t("Default")}
        </legend>
        <Input
          label={t("Binary path")}
          disabled={launchLocked}
          placeholder={
            id === "muse"
              ? "muse"
              : id === "fx"
                ? "fx"
                : id === "kiro"
                  ? "kiro-cli"
                  : pi
                    ? "pi"
                    : codex
                      ? "codex"
                      : "claude-agent-acp"
          }
          value={profile.binaryPath}
          autoComplete="off"
          onChange={(event) => edit({ binaryPath: event.target.value })}
        />
        {id === "muse" && (
          <Textarea
            label={t("Custom models")}
            description={t("One Muse model ID per line. Refresh after saving.")}
            value={(profile.customModels ?? []).join("\n")}
            onChange={(event) => edit({ customModels: event.target.value.split("\n") })}
          />
        )}
        {!binaryOnly && (
          <>
            <Input
              label={t("{name} path", {
                name: pi ? "PI_CODING_AGENT_DIR" : codex ? "CODEX_HOME" : "CLAUDE_CONFIG_DIR",
              })}
              disabled={launchLocked}
              value={profile.homePath}
              autoComplete="off"
              onChange={(event) => edit({ homePath: event.target.value })}
            />
            {pi ? (
              <p className="text-xs text-muted">
                {t(
                  "Pair --provider with --model. Use --no-approve to keep project extensions disabled. The app manages Pi session and RPC flags.",
                )}
              </p>
            ) : codex ? (
              <Input
                label={t("Shadow home path")}
                description={t(
                  "To share history, use the same CODEX_HOME path and a different shadow home for each account.",
                )}
                disabled={launchLocked}
                value={profile.shadowHomePath}
                autoComplete="off"
                onChange={(event) => edit({ shadowHomePath: event.target.value })}
              />
            ) : (
              <>
                <SelectRoot
                  label={t("Router preset")}
                  options={[
                    { value: "default", label: t("Claude default") },
                    { value: "openrouter", label: "OpenRouter" },
                    { value: "local", label: `${t("Local router")} (127.0.0.1:3456)` },
                  ]}
                  value={profile.preset || "default"}
                  onValueChange={(value) => edit({ preset: value === "default" ? "" : value })}
                >
                  <SelectControl disabled={launchLocked}>
                    <SelectTrigger aria-label={t("Router preset")} className="w-auto gap-1 px-2" />
                    <SelectPopup />
                  </SelectControl>
                </SelectRoot>
                <p className="text-xs text-muted">
                  {t(
                    "Use a separate configuration directory for each router. Router presets clear inherited Claude credentials.",
                  )}
                </p>
                <Input
                  inputMode="numeric"
                  label={t("Auto-compact after")}
                  description={t("100,000 to 1,000,000 tokens. Leave empty for the provider default.")}
                  value={compact}
                  onChange={(event) => {
                    setCompact(event.target.value);
                    edit({});
                  }}
                />
                <SelectRoot
                  label="Claude in Chrome"
                  options={[
                    { value: "manual", label: t("Use Claude settings") },
                    { value: "detect", label: t("Detect installed extension") },
                  ]}
                  value={profile.detectChrome ? "detect" : "manual"}
                  onValueChange={(value) => edit({ detectChrome: value === "detect" })}
                >
                  <SelectControl disabled={launchLocked}>
                    <SelectTrigger aria-label="Claude in Chrome" className="w-auto" />
                    <SelectPopup />
                  </SelectControl>
                </SelectRoot>
                <p className="text-xs text-muted">
                  {t(
                    "Detection lets Claude request access to your signed-in browser when its extension is installed. Use --chrome or --no-chrome below to override detection. Claude policies still apply.",
                  )}
                </p>
                <p className="text-xs text-muted">
                  {t("To show task progress, set CLAUDE_CODE_ENABLE_TODO_TOOLS to 1 in Environment.")}
                </p>
                <SelectRoot
                  label={t("Compact idle threads")}
                  options={[
                    { value: "onReturn", label: t("When you return") },
                    { value: "beforeCacheExpires", label: t("Before the cache expires (beta)") },
                    { value: "off", label: t("Never") },
                  ]}
                  value={profile.idleCompaction || "onReturn"}
                  onValueChange={(idleCompaction) => edit({ idleCompaction })}
                >
                  <SelectControl>
                    <SelectTrigger aria-label={t("Compact idle threads")} className="w-auto gap-1 px-2" />
                    <SelectPopup />
                  </SelectControl>
                </SelectRoot>
                <p className="text-xs text-muted">
                  {t(
                    "For long threads over 200,000 tokens. Automatic compaction requires a running Claude ACP bridge with idle compaction support and a one-hour cache. Changes apply on the next launch.",
                  )}
                </p>
              </>
            )}
            <Textarea
              label={t("Launch arguments")}
              disabled={launchLocked}
              description={t("One literal argument per line. Keep credentials in the provider.")}
              rows={2}
              value={args}
              spellCheck={false}
              onChange={(event) => {
                setArgs(event.target.value);
                edit({});
              }}
            />
          </>
        )}
        {(error || view.problem) && (
          <p role="alert" className="text-sm text-danger">
            {error || view.problem}
          </p>
        )}
        {saved && <p role="status">{t("Saved. New launches use this profile.")}</p>}
        <Button size="sm" type="submit" className="self-start">
          {t("Save profile")}
        </Button>
      </fieldset>
    </form>
  );
}
