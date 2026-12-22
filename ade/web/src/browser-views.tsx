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
import { useId } from "react";
import type { BrowserProblem, LocalServer, RecentPage } from "./browser-ipc";
import { Icon, IconButton } from "./icon";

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
  const shown = recent.slice(0, RECENT_SHOWN);
  // A panel may show several tabs' start pages at once: each names its sections by ids of its own.
  const id = useId();
  const serversId = `${id}-servers`;
  const recentId = `${id}-recent`;
  return (
    <div className="flex h-full flex-col gap-6 overflow-auto p-4 text-sm">
      <EmptyStateRoot aria-label="Browser start page">
        <EmptyStateIcon>
          <Icon name="globe" className="size-6" />
        </EmptyStateIcon>
        <EmptyStateBody>
          <EmptyStateTitle>Open a page</EmptyStateTitle>
          <EmptyStateDescription>
            Type an address, a search or a file path above, or open a server running in this worktree.
          </EmptyStateDescription>
        </EmptyStateBody>
      </EmptyStateRoot>
      <section aria-labelledby={serversId} className="flex flex-col gap-1">
        <h2 id={serversId} className="font-medium">
          Local servers
        </h2>
        {servers === undefined ? (
          <p role="status" className="text-secondary">
            Looking for servers…
          </p>
        ) : servers.length === 0 ? (
          <p className="text-secondary">No local servers found in this worktree.</p>
        ) : (
          <ul className="flex flex-wrap gap-2">
            {servers.map((server) => (
              <li key={server.port}>
                <Button variant="secondary" size="sm" onClick={() => onOpen(`http://localhost:${server.port}`)}>
                  {`localhost:${server.port} · ${server.command}`}
                </Button>
              </li>
            ))}
          </ul>
        )}
      </section>
      {shown.length > 0 && (
        <section aria-labelledby={recentId} className="flex flex-col gap-1">
          <div className="flex items-center justify-between">
            <h2 id={recentId} className="font-medium">
              Recently visited
            </h2>
            <Button variant="ghost" size="sm" onClick={() => onForget(null)}>
              Clear
            </Button>
          </div>
          <ul className="flex flex-col">
            {shown.map((page) => (
              <li key={page.url} className="flex items-center gap-1 rounded-md hover:bg-surface-muted">
                <button
                  type="button"
                  title={page.url}
                  className="min-w-0 flex-1 px-2 py-1 text-left"
                  onClick={() => onOpen(page.url)}
                >
                  <span className="block truncate">{page.title || page.url}</span>
                  {page.title && <span className="block truncate text-xs text-secondary">{page.url}</span>}
                </button>
                <IconButton
                  label={`Forget ${page.title || page.url}`}
                  icon="close"
                  onClick={() => onForget(page.url)}
                />
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}

/** A page that failed or crashed, in its place. */
export function ProblemView({ problem, onRetry }: { problem: BrowserProblem; onRetry: () => void }) {
  const copy = problemCopy(problem);
  return (
    <EmptyStateRoot className="h-full" aria-label="Page problem">
      <EmptyStateIcon>
        <Icon name={problem.kind === "crashed" ? "circle-alert" : "triangle-alert"} className="size-6" />
      </EmptyStateIcon>
      <EmptyStateBody>
        <EmptyStateTitle>{copy.title}</EmptyStateTitle>
        <EmptyStateDescription>{copy.description}</EmptyStateDescription>
      </EmptyStateBody>
      <EmptyStateActions>
        <Button variant="secondary" onClick={onRetry}>
          {problem.kind === "crashed" ? "Reload" : "Try again"}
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
  const copy = problemCopy(problem);
  return (
    <div role="status" className="flex flex-none items-center gap-2 border-b border-border-subtle px-3 py-1 text-xs">
      <Icon name={problem.kind === "download" ? "info" : "triangle-alert"} className="size-3.5 text-secondary" />
      <span className="min-w-0 flex-1 truncate" title={problem.url}>
        <span className="font-medium">{copy.title}.</span> {copy.description}
      </span>
      {problem.kind === "download" && isWeb(problem.url) && (
        <Button variant="ghost" size="sm" onClick={() => onOpenOutside(problem.url)}>
          Open in your browser
        </Button>
      )}
      <IconButton label="Dismiss" icon="close" onClick={onDismiss} />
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
    <div role="status" className="flex flex-none items-center gap-2 border-b border-border-subtle px-3 py-1 text-xs">
      <Icon name="inspector" className="size-3.5 text-secondary" />
      <span className="min-w-0 flex-1 truncate">
        {commenting
          ? t("Click an element to comment. Escape cancels.")
          : t("Click an element to attach it to the message. Escape cancels.")}
      </span>
      {onComment && (
        <Button variant="ghost" size="sm" aria-pressed={commenting} onClick={onComment}>
          {t("Comment")}
        </Button>
      )}
      {onArea && (
        <Button variant="ghost" size="sm" onClick={onArea}>
          {t("Select area")}
        </Button>
      )}
      <Button variant="ghost" size="sm" onClick={onCancel}>
        {t("Cancel")}
      </Button>
    </div>
  );
}
