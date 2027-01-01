import { useTranslation } from "./internationalization";
// What the browser tab shows besides the page: the start page, the page that failed or crashed, and the rows over the
// page for a pick, a refused address or a download. The native page sits above the window's DOM, so nothing here may
// overlap it: the rows take room from the page, and a failed page hides it.

import { Button } from "@rokartur/ui/button";
import {
  EmptyStateActions,
  EmptyStateBody,
  EmptyStateDescription,
  EmptyStateIcon,
  EmptyStateRoot,
  EmptyStateTitle,
} from "@rokartur/ui/empty-state";
import { useId, type ReactNode } from "react";
import type { BrowserProblem, LocalServer, RecentPage } from "./browser-ipc";
import { ago, GlyphButton, SmallButton } from "./forge-panel-parts";
import { Icon, IconButton, ToolbarGlyph } from "./icon";

/** How many recent pages the start page lists. */
export const RECENT_SHOWN = 8;

/** The host of `url` for a sentence, or the address itself when it has none. */
function hostOf(url: string) {
  try {
    const parsed = new URL(url);
    return parsed.protocol === "file:" ? decodeURIComponent(parsed.pathname) : parsed.host || url;
  } catch {
    return url;
  }
}

const isWeb = (url: string) => /^https?:\/\//i.test(url);

/** The words for a problem, as the tab shows them. */
export function problemCopy(problem: BrowserProblem): { title: string; description: string } {
  switch (problem.kind) {
    case "unreachable":
      return {
        title: "This page can't be reached",
        description: problem.url.startsWith("file:")
          ? `${hostOf(problem.url)} could not be opened. It may have moved, or its folder is no longer shared.`
          : `${hostOf(problem.url)} did not answer, or the address is wrong.`,
      };
    case "crashed":
      return { title: "This page stopped working", description: "Its process ended. Reload to start it again." };
    case "blocked":
      return {
        title: "Address not opened",
        description: isWeb(problem.url)
          ? "The preview does not open Agent's own pages."
          : "The preview opens http and https pages and files on this computer.",
      };
    case "download":
      return {
        title: "Download not saved",
        description: "The preview does not save files. Open the page in your browser to download it.",
      };
  }
}

/** Whether a problem takes the page's place rather than a row over it. */
export const replacesPage = (problem: BrowserProblem | null) =>
  problem?.kind === "unreachable" || problem?.kind === "crashed";

export function StartPage({
  recent,
  servers,
  onOpen,
  onForget,
}: {
  recent: RecentPage[];
  /** The servers in the session's worktree; undefined until the first look ends. */
  servers: LocalServer[] | undefined;
  onOpen: (address: string) => void;
  /** Forgets one page, or every page for null. */
  onForget: (url: string | null) => void;
}) {
  const t = useTranslation();
  const shown = recent.slice(0, RECENT_SHOWN);
  if (!shown.length && !servers?.length)
    return (
      <div
        role="group"
        aria-label={t("Browser start page")}
        className="flex h-full flex-col items-center justify-center p-6 text-center"
      >
        <div className="relative mb-6 size-9 *:absolute *:size-9 *:rounded-control *:border *:border-border *:bg-surface">
          <span className="bottom-0.5 -left-1.5 scale-84" />
          <span className="bottom-0.5 left-1.5 scale-84" />
          <span className="bottom-0 left-0 flex items-center justify-center text-muted">
            <Icon name="globe" className="size-4.5" />
          </span>
        </div>
        <h2 className="text-xl font-semibold">{t("No preview yet")}</h2>
        <p className="mt-1 max-w-96 text-sm text-muted">
          {t(
            "Type a URL above, or run a dev script. Local servers this thread starts will show up here automatically.",
          )}
        </p>
      </div>
    );
  return (
    <div role="group" aria-label={t("Browser start page")} className="h-full overflow-y-auto px-5 py-8 text-sm">
      <div className="mx-auto flex max-w-xl flex-col gap-6">
        {shown.length > 0 && (
          <Listed
            name={t("Recently used")}
            icon={<Icon name="clock" />}
            action={
              <SmallButton icon="close" onClick={() => onForget(null)}>
                {t("Clear")}
              </SmallButton>
            }
          >
            {shown.map((page) => {
              const place = shortAddress(page.url);
              const name = page.title || place;
              const detail = [page.title && place, page.visited > 0 && ago(page.visited, t)].filter(Boolean);
              return (
                <li key={page.url} className="group/visited relative">
                  <Opens name={name} detail={detail.join(" · ")} title={page.url} onOpen={() => onOpen(page.url)} />
                  <GlyphButton
                    icon="close"
                    label={t("Forget {name}", { name })}
                    onClick={() => onForget(page.url)}
                    className="absolute top-1/2 right-3 -translate-y-1/2 opacity-0 group-hover/visited:opacity-100 focus-visible:opacity-100"
                  />
                </li>
              );
            })}
          </Listed>
        )}
        {!!servers?.length && (
          <Listed
            name={t("Local servers")}
            icon={<ToolbarGlyph name="server" />}
            note={t("Select a live local server to open it in this browser tab.")}
          >
            {servers.map(({ port, command }) => (
              <li key={port}>
                <Opens name={command} detail={`localhost:${port}`} onOpen={() => onOpen(`http://localhost:${port}`)} />
              </li>
            ))}
          </Listed>
        )}
      </div>
    </div>
  );
}

/** An address without its scheme, as it stands under a page's title. */
export const shortAddress = (url: string) => url.replace(/^[^:/]+:\/\//, "").replace(/\/+$/, "");

/** A framed list under its name. */
function Listed({
  name,
  icon,
  action,
  note,
  children,
}: {
  name: string;
  icon: ReactNode;
  action?: ReactNode;
  note?: string;
  children: ReactNode;
}) {
  // A panel may show several tabs' start pages at once: each names its lists by ids of its own.
  const id = useId();
  return (
    <section aria-labelledby={id} className="flex flex-col gap-3">
      <div className="flex h-5 items-center gap-2 text-muted">
        {icon}
        <h2 id={id} className="flex-1 font-medium">
          {name}
        </h2>
        {action}
      </div>
      <ul className="divide-y divide-border-subtle overflow-hidden rounded-panel border border-border bg-surface">
        {children}
      </ul>
      {note && <p className="px-1 text-xs text-muted">{note}</p>}
    </section>
  );
}

function Opens({ name, detail, title, onOpen }: { name: string; detail: string; title?: string; onOpen: () => void }) {
  return (
    <button
      type="button"
      title={title}
      onClick={onOpen}
      className="flex w-full min-w-0 items-center gap-3 p-3 text-left [--focus-outline-offset:-2px] group-hover/visited:pr-10 hover:bg-hover active:bg-surface-pressed"
    >
      <Icon name="globe" className="size-4 flex-none text-muted" />
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="truncate font-medium">{name}</span>
        <span className="truncate text-xs text-muted">{detail}</span>
      </span>
    </button>
  );
}

/** A page that failed or crashed, in its place. */
export function ProblemView({ problem, onRetry }: { problem: BrowserProblem; onRetry: () => void }) {
  const t = useTranslation();
  const copy = problemCopy(problem);
  return (
    <EmptyStateRoot className="h-full" aria-label={t("Page problem")}>
      <EmptyStateIcon>
        <Icon name={problem.kind === "crashed" ? "circle-alert" : "triangle-alert"} className="size-6" />
      </EmptyStateIcon>
      <EmptyStateBody>
        <EmptyStateTitle>{t(copy.title)}</EmptyStateTitle>
        <EmptyStateDescription>{t(copy.description)}</EmptyStateDescription>
      </EmptyStateBody>
      <EmptyStateActions>
        <Button variant="secondary" onClick={onRetry}>
          {problem.kind === "crashed" ? t("Reload") : t("Try again")}
        </Button>
      </EmptyStateActions>
    </EmptyStateRoot>
  );
}

/** A refused address or a download, in a row over the page. */
export function NoticeBar({
  problem,
  onOpenOutside,
  onDismiss,
}: {
  problem: BrowserProblem;
  /** Opens the address in the user's browser; only http and https addresses offer it. */
  onOpenOutside: (url: string) => void;
  onDismiss: () => void;
}) {
  const t = useTranslation();
  const copy = problemCopy(problem);
  return (
    <div
      role="status"
      className="flex flex-none items-center gap-2 border-b border-border-subtle px-3 py-1 text-xs transition-opacity duration-(--duration-standard) starting:opacity-0"
    >
      <Icon name={problem.kind === "download" ? "info" : "triangle-alert"} className="size-3.5 text-secondary" />
      <span className="min-w-0 flex-1" title={problem.url}>
        <span className="font-medium">{t(copy.title)}.</span> {t(copy.description)}
      </span>
      {problem.kind === "download" && isWeb(problem.url) && (
        <Button variant="ghost" size="xs" onClick={() => onOpenOutside(problem.url)}>
          {t("Open in your browser")}
        </Button>
      )}
      <IconButton label={t("Dismiss")} icon="close" onClick={onDismiss} />
    </div>
  );
}

/** The row while the user picks an element on the page. */
export function PickBar({
  onCancel,
  onArea,
  onComment,
  commenting,
}: {
  onCancel: () => void;
  onArea?: () => void;
  onComment?: () => void;
  commenting?: boolean;
}) {
  const t = useTranslation();
  return (
    <div
      role="status"
      className="flex flex-none items-center gap-2 border-b border-border-subtle px-3 py-1 text-xs transition-opacity duration-(--duration-standard) starting:opacity-0"
    >
      <Icon name="inspector" className="size-3.5 text-accent-ink glow" />
      <span className="min-w-0 flex-1">
        {commenting
          ? t("Click an element to comment. Escape cancels.")
          : t("Click an element to attach it to the message. Escape cancels.")}
      </span>
      {onComment && (
        <Button variant="ghost" size="xs" aria-pressed={commenting} onClick={onComment}>
          {t("Comment")}
        </Button>
      )}
      {onArea && (
        <Button variant="ghost" size="xs" onClick={onArea}>
          {t("Select area")}
        </Button>
      )}
      <Button variant="ghost" size="xs" onClick={onCancel}>
        {t("Cancel")}
      </Button>
    </div>
  );
}
