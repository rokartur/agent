// The row of a tool, a host or an issue tracker on the Source control page: its mark with a state dot, what the app
// knows about it, and a fold with its settings. Adapted from T3 Code, DiscoveryItemRow in
// apps/web/src/components/settings/SourceControlSettings.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Input } from "@rokartur/ui/input";
import { Button } from "@rokartur/ui/prompt-input";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { useState, type ReactNode } from "react";
import { notify } from "./add-project-toasts";
import { cn } from "cn";
import { forgeSettings, forgeSettingsSave, type ForgeSettings } from "./forge-ipc";
import { HostMark, type HostMarkName } from "./host-mark";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { SecretSource } from "./secret-provider";
import { SettingsRow } from "./settings-layout";

const KEY = ["forge-settings"];

export type ForgeDraft = {
  settings: ForgeSettings;
  /** Changes a field that is still being typed in. */
  edit: (part: Partial<ForgeSettings>) => void;
  /** Saves what was typed, when a field is left. */
  commit: () => void;
  /** Changes and saves at once. */
  set: (part: Partial<ForgeSettings>) => void;
};

/** The saved settings with what is being typed over them. */
export function useForgeDraft(onHosts: () => void) {
  const t = useTranslation();
  const client = useQueryClient();
  const saved = useQuery({ queryKey: KEY, queryFn: forgeSettings });
  const [draft, setDraft] = useState<ForgeSettings>();
  const settings = draft ?? saved.data;
  if (!settings) return { problem: saved.error, forge: null };
  const save = async (next: ForgeSettings) => {
    setDraft(next);
    try {
      client.setQueryData(KEY, await forgeSettingsSave(next));
    } catch (failure) {
      // The draft stays, so the field can be put right.
      return notify({ type: "error", title: t("Could not save settings"), description: String(failure) });
    }
    setDraft((now) => (now === next ? undefined : now));
    if (next.hosts !== saved.data?.hosts) onHosts();
  };
  const forge: ForgeDraft = {
    settings,
    edit: (part) => setDraft({ ...settings, ...part }),
    commit: () => draft && void save(draft),
    set: (part) => void save({ ...settings, ...part }),
  };
  return { problem: null, forge };
}

export function ForgeRow({
  id,
  mark,
  name,
  version,
  badge,
  ready,
  summary,
  control,
  children,
}: {
  id?: string;
  mark: HostMarkName;
  name: string;
  version?: string;
  badge?: string;
  ready: boolean;
  summary: ReactNode;
  control?: ReactNode;
  /** The settings under the row's fold. */
  children?: ReactNode;
}) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const reduced = document.documentElement.dataset.reducedMotion === "true";
  return (
    <div id={id} role="group" aria-label={name} tabIndex={-1} className="forge-row">
      <div className="flex items-center justify-between gap-3">
        <div className="min-w-0 flex-1 space-y-1">
          <div className="flex min-w-0 flex-wrap items-center gap-2">
            <span className="relative inline-flex size-5 shrink-0 items-center justify-center">
              <HostMark name={mark} className="size-4.5 text-foreground/80" />
              <span aria-hidden data-ready={ready ? "" : undefined} className="forge-dot" />
            </span>
            <span className="truncate text-sm leading-5 font-medium">{name}</span>
            {version && <code className="text-xs break-all text-muted">{version}</code>}
            {badge && <span className="forge-badge">{badge}</span>}
          </div>
          <p className="text-xs leading-normal break-words text-muted">{summary}</p>
        </div>
        <div className="flex shrink-0 items-center gap-2">
          {children && (
            <Button
              size="icon-xs"
              variant="ghost"
              aria-expanded={open}
              aria-label={t("Toggle {label} details", { label: name })}
              onClick={() => setOpen(!open)}
            >
              <Icon
                name="chevron-down"
                className={cn("size-3.5 transition-transform motion-reduce:transition-none", open && "rotate-180")}
              />
            </Button>
          )}
          {control}
        </div>
      </div>
      <AnimatePresence initial={false}>
        {open && (
          <motion.div
            initial={{ height: 0, overflow: "hidden" }}
            animate={{ height: "auto", transitionEnd: { overflow: "visible" } }}
            exit={{ height: 0, overflow: "hidden" }}
            transition={{ duration: reduced ? 0 : 0.2 }}
          >
            <div className="forge-details">{children}</div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

/** A line of text saved when the field is left. */
export function TextRow({
  title,
  description,
  value,
  placeholder,
  onEdit,
  onCommit,
  secret,
}: {
  title: string;
  description?: ReactNode;
  value: string;
  placeholder?: string;
  onEdit: (value: string) => void;
  onCommit: () => void;
  /** Takes a `keychain:` or `op://` reference: the host refuses a secret itself. */
  secret?: { clear: () => void };
}) {
  return (
    <SettingsRow
      title={title}
      description={description}
      control={
        <div className="forge-field">
          <Input
            label={title}
            hideLabel
            spellCheck={false}
            autoComplete="off"
            placeholder={placeholder}
            value={value}
            onChange={(event) => onEdit(event.target.value)}
            onBlur={onCommit}
          />
          {secret && (
            <SecretSource onlyReferences value={value} set={(next) => (next ? onEdit(next) : secret.clear())} />
          )}
        </div>
      }
    />
  );
}
