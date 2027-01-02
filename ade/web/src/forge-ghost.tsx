// What a pull request or an issue shows until it is read, and when it cannot be. After T3 Code's PullRequestGhosts.tsx
// and PullRequestsUnavailableState at 146d4b69. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { cn } from "cn";
import type { ReactNode } from "react";
import type { ForgeKind, ForgeRow, ForgeScope } from "./forge-ipc";
import { Cards } from "./forge-list-states";
import { isWeb } from "./forge-model";
import { moment, repository } from "./forge-panel-model";
import { ago, Face, GlyphButton } from "./forge-panel-parts";
import { kindIcon } from "./forge-row";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";
import { fadesToContent } from "./motion";
import { linkState } from "./thread-links-model";

function Bar({ className }: { className: string }) {
  return <span aria-hidden className={cn("block h-3 flex-none rounded bg-foreground/8", className)} />;
}

type Known = { kind: ForgeKind; number: number; row?: ForgeRow; back?: () => void };

function Crumbs({ kind, number, row, back, children }: Known & { children?: ReactNode }) {
  return (
    <div className="flex h-7 items-center gap-2 px-4">
      {back && <BackButton kind={kind} back={back} />}
      <span className="flex min-w-0 flex-1 items-center gap-1 text-xs font-medium">
        {row ? (
          <>
            <span className="min-w-0 truncate text-muted">{repository(row.url)}</span>
            <span className={linkState({ state: row.state, pull: { draft: row.draft } }).tone}>#{number}</span>
          </>
        ) : (
          <>
            <Bar className="w-24" />
            <span className="text-muted">#{number}</span>
          </>
        )}
      </span>
      {children}
    </div>
  );
}

export function BackButton({ kind, back }: { kind: ForgeKind; back: () => void }) {
  const t = useTranslation();
  return (
    <GlyphButton
      icon="arrow-left"
      label={t(kind === "issues" ? "Back to issues" : "Back to pull requests")}
      className="-ml-1.5"
      onClick={back}
    />
  );
}

/** The head as it will be, with what the list knows of the item in it, and bars for the rest. */
export function ItemGhost({ scope, ...known }: Known & { scope: ForgeScope }) {
  const { kind, row } = known;
  const t = useTranslation();
  const pull = kind === "pull_requests";
  const updated = moment(row?.updated);
  return (
    <div
      ref={row ? undefined : fadesToContent}
      role="status"
      aria-label={t(pull ? "Loading pull request" : "Loading issue")}
      className={cn("flex min-h-0 flex-1 flex-col overflow-hidden bg-background pt-1.5", !row && "animate-skeleton")}
    >
      <Crumbs {...known}>{pull && <Bar className="h-6 w-16 rounded-md" />}</Crumbs>
      <div className={cn("px-4 pt-1 pb-4", pull && "border-b border-border/60")}>
        <div className="flex min-h-7 items-center">
          {row ? (
            <h2 className="line-clamp-2 min-w-0 text-base leading-snug font-semibold">{row.title}</h2>
          ) : (
            <Bar className="h-5 w-4/5 max-w-md" />
          )}
        </div>
        <div className="mt-2 flex min-h-5 items-center gap-2 text-xs text-muted">
          {row ? (
            <>
              <span className="flex min-w-0 items-center gap-1.5">
                <Face login={row.author} size={16} picture={{ scope, url: row.picture }} />
                <span className="truncate font-medium text-foreground">{row.author}</span>
              </span>
              {updated > 0 && <span className="flex-none">{t("updated {time}", { time: ago(updated, t) })}</span>}
            </>
          ) : (
            <>
              <Bar className="size-4 rounded-full" />
              <Bar className="w-14" />
              <Bar className="w-16" />
            </>
          )}
        </div>
        {pull && (
          <div className={cn("mt-4 flex min-h-5 items-center gap-2", row && "animate-skeleton")}>
            <Bar className="w-12" />
            <Bar className="w-32" />
            <Bar className="ml-auto w-10" />
            <Bar className="w-20" />
          </div>
        )}
      </div>
      <div className={cn("flex flex-col gap-3 px-4 py-4", row && "animate-skeleton")}>
        {["w-20", "w-28", "w-24"].map((width) => (
          <div key={width} className="flex items-center gap-2">
            <Bar className="w-20" />
            <Bar className={width} />
          </div>
        ))}
        {["w-11/12", "w-4/5", "w-3/5"].map((width) => (
          <Bar key={width} className={width} />
        ))}
      </div>
    </div>
  );
}

/** Why it is not here, and the two ways on: another try, and the host's own page. */
export function ItemUnavailable({
  session,
  error,
  busy,
  retry,
  ...known
}: Known & { session: string; error: string; busy: boolean; retry: () => void }) {
  const { kind, number, row } = known;
  const t = useTranslation();
  const pull = kind === "pull_requests";
  const missing = pull && /not found|could not resolve to/i.test(error);
  return (
    <div className="flex min-h-0 flex-1 flex-col bg-background pt-1.5">
      <Crumbs {...known} />
      <div
        role="alert"
        className="flex min-h-0 flex-1 flex-col items-center justify-center-safe gap-6 overflow-y-auto p-6 text-center text-balance md:p-12 [&>*]:shrink-0"
      >
        <Cards icon={kindIcon(kind)} />
        <div className="flex max-w-sm flex-col items-center">
          <h2 className="text-xl font-semibold">
            {missing
              ? t("Pull request #{number} not found", { number })
              : t(pull ? "Could not load this pull request" : "Could not load this issue")}
          </h2>
          <p className="mt-1 text-sm wrap-anywhere whitespace-pre-wrap text-muted">
            {missing
              ? t("It may be an issue rather than a pull request, or this account can't see it.")
              : error.replace(/^Error: /, "")}
          </p>
        </div>
        <div className="flex flex-wrap justify-center gap-2">
          <Button variant="secondary" size="sm" disabled={busy} onClick={retry}>
            <Icon name="refresh-cw" className="size-3.5" />
            {t("Retry")}
          </Button>
          {row && isWeb(row.url) && (
            <Button variant="secondary" size="sm" onClick={() => void openLink(session, row.url)}>
              <Icon name="external-link" className="size-3.5" />
              {t("Open on host")}
            </Button>
          )}
        </div>
      </div>
    </div>
  );
}
