// What went wrong in a thread, over the top of its timeline, after T3 Code's ThreadErrorBanner and
// ProviderStatusBanner (apps/web/src/components/chat). Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/prompt-input";
import { useQuery } from "@tanstack/react-query";
import { cn } from "cn";
import { useRef, useState, type ReactNode } from "react";
import { useComing } from "./coming";
import { Icon, ToolbarGlyph } from "./icon";
import { useTranslation } from "./internationalization";
import type { ProviderEntry } from "./providers";
import { providersView, providerStatus } from "./providers-ipc";

/** The lane over the top of the timeline. It takes no room and no clicks beside its alerts. `alone`: a new thread has no
 * timeline, and its first row stands halfway down. */
export function ThreadAlerts({ alone, children }: { alone: boolean; children?: ReactNode }) {
  return (
    <div
      data-thread-alerts=""
      className={cn("pointer-events-none z-30 h-0 flex-none", alone ? "absolute inset-x-0 top-0" : "relative")}
    >
      <div className="absolute inset-x-0 top-0 flex flex-col items-center">{children}</div>
    </div>
  );
}

export function ThreadAlert({
  tone,
  title,
  children,
  action,
  onDismiss,
  dismissLabel = "Dismiss error",
}: {
  tone: "info" | "error";
  title?: string;
  children: ReactNode;
  action?: ReactNode;
  onDismiss?: () => void;
  dismissLabel?: string;
}) {
  const t = useTranslation();
  const error = tone === "error";
  const node = useRef<HTMLDivElement>(null);
  useComing(node, { from: { y: -6 }, to: { y: -3 } });
  return (
    <div ref={node} className="pointer-events-auto w-fit max-w-[min(48rem,calc(100%-2rem))] pt-3">
      <div
        role={error ? "alert" : "status"}
        data-tone={tone}
        style={{
          background: `color-mix(in srgb, color-mix(in srgb, var(--${error ? "color-danger" : "color-accent"}) 4%, var(--color-background)) var(--appearance-glass, 80%), transparent)`,
          backdropFilter: "var(--composer-backdrop)",
          WebkitBackdropFilter: "var(--composer-backdrop)",
        }}
        className={cn(
          "flex items-start gap-2 rounded-panel border px-3.5 py-3 text-sm shadow-resting",
          error ? "border-[color-mix(in_srgb,var(--color-danger)_32%,transparent)]" : "border-border",
        )}
      >
        <span className="flex h-6 flex-none items-center">
          <Icon name={error ? "circle-alert" : "info"} className={cn("size-4", error ? "text-danger" : "text-muted")} />
        </span>
        <div className="flex min-w-0 flex-1 flex-col gap-1 pt-0.5">
          {title && <p className="font-medium">{title}</p>}
          <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2">
            <div
              className={cn(
                "max-h-40 min-w-0 overflow-y-auto wrap-anywhere",
                title ? "text-muted" : error && "text-[#b91c1c]/80 dark:text-[#f87171]/80",
              )}
            >
              {children}
            </div>
            {action}
          </div>
        </div>
        {onDismiss && (
          <Button
            size="icon-xs"
            variant="ghost"
            aria-label={t(dismissLabel)}
            title={t(dismissLabel)}
            onClick={onDismiss}
          >
            <ToolbarGlyph name="x" className="size-3.5" />
          </Button>
        )}
      </div>
    </div>
  );
}

type Setup = { entry: ProviderEntry; missing: boolean };

/** The thread's agent when it cannot start because it is not installed or signed out; `failed` says it did not start. */
export function useAgentSetup(command: readonly string[] | undefined, served: boolean, failed: boolean): Setup | null {
  const entry = useQuery({
    queryKey: ["providers"],
    queryFn: providersView,
    enabled: failed,
    staleTime: 30_000,
    select: (view) => {
      const line = JSON.stringify(command);
      return view.providers.find((one) => JSON.stringify(one.command) === line || (served && one.id === "agent-serve"));
    },
  }).data;
  const status = useQuery({
    queryKey: ["provider-status", entry?.id, entry?.default_account],
    queryFn: () => providerStatus(entry!.id, entry!.default_account),
    enabled: failed && !!entry && entry.path !== null,
    staleTime: 5 * 60_000,
    retry: false,
  }).data;
  if (!failed || !entry) return null;
  if (entry.path === null) return { entry, missing: true };
  return status?.auth.state === "signed_out" ? { entry, missing: false } : null;
}

/** The setups the user closed, until the app quits. */
const dismissed = new Set<string>();

export function AgentSetupAlert({ setup: { entry, missing }, onSetUp }: { setup: Setup; onSetUp?: () => void }) {
  const t = useTranslation();
  const [, draw] = useState(0);
  const key = JSON.stringify([entry.id, missing]);
  if (dismissed.has(key)) return null;
  const values = { provider: entry.name, computer: t("this computer") };
  return (
    <ThreadAlert
      tone="info"
      title={
        missing
          ? t("{provider} is not set up on {computer}", values)
          : t("{provider} is not signed in on {computer}", values)
      }
      action={
        onSetUp && (
          <Button size="xs" variant="default" onClick={onSetUp}>
            {t("Set up {provider}", values)}
          </Button>
        )
      }
      dismissLabel={t("Dismiss {provider} setup", values)}
      onDismiss={() => {
        dismissed.add(key);
        draw((count) => count + 1);
      }}
    >
      {missing ? t("Install it and sign in. It takes about a minute.") : t("Sign in to use it here.")}
    </ThreadAlert>
  );
}

/** Over the whole conversation while files are dragged on it. */
export function DropOverlay() {
  const t = useTranslation();
  const frame = useRef<HTMLDivElement>(null);
  useComing(frame, { from: { scale: 0.985 }, to: {}, quick: true });
  return (
    <div
      ref={frame}
      data-drop-overlay=""
      className="pointer-events-none absolute inset-2 z-40 flex items-center justify-center rounded-surface border-2 border-dashed border-[color-mix(in_srgb,var(--system-accent)_60%,transparent)] bg-[color-mix(in_srgb,var(--system-accent)_3.5%,transparent)]"
    >
      <div
        role="status"
        className="flex items-center gap-2 rounded-full border border-[color-mix(in_srgb,var(--system-accent)_25%,transparent)] bg-background px-4 py-2.5 text-sm font-medium shadow-raised"
      >
        <Icon name="paperclip" className="size-4 text-accent" />
        {t("Drop files to attach")}
      </div>
    </div>
  );
}
