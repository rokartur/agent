// The row of a `Page` call (page-view.ts): the page the agent sent, where it is, and what it answered. The CLI serves
// the page from the session's own server and opens it in the user's browser; ADE offers the browser tab too, and the
// saved copy when the server has stopped.

import { Button } from "@rokartur/ui/button";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";
import type { PageCall } from "./page-view";

export function PageCard({
  page,
  onOpen,
  onOpenOutside = (url) => void openLink("", url).catch(() => undefined),
}: {
  page: PageCall;
  /** Opens an address or a saved file in the browser tab; the card offers only the user's browser without it. */
  onOpen?: (address: string) => void;
  onOpenOutside?: (url: string) => void;
}) {
  const t = useTranslation();
  return (
    <section
      aria-label={`${t("Page")}: ${page.title}`}
      className="my-2 flex flex-col gap-2 rounded-control border border-border px-3 py-2 text-sm"
    >
      <div className="flex items-center gap-2">
        <Icon name="file-text" className="text-secondary" />
        <span className="min-w-0 flex-1 truncate font-medium">{page.title}</span>
        {page.waiting && (
          <span role="status" className="flex items-center gap-1 text-xs text-secondary">
            <Icon name="loader-circle" className="size-3.5 animate-spin" />
            {t("Waiting for the page to answer")}
          </span>
        )}
      </div>
      {page.mocks.length > 0 && <p className="text-xs text-secondary">{`${t("Choices")}: ${page.mocks.join(", ")}`}</p>}
      {(page.url || (onOpen && page.saved)) && (
        <div className="flex flex-wrap items-center gap-2">
          {page.url && onOpen && (
            <Button variant="secondary" size="sm" onClick={() => onOpen(page.url!)}>
              {t("Open in the browser tab")}
            </Button>
          )}
          {page.url && (
            <Button variant="ghost" size="sm" onClick={() => onOpenOutside(page.url!)}>
              {t("Open in your browser")}
            </Button>
          )}
          {onOpen && page.saved && (
            <Button variant="ghost" size="sm" onClick={() => onOpen(page.saved!)}>
              {t("Open the saved copy")}
            </Button>
          )}
        </div>
      )}
      {page.saved && (
        <p className="truncate text-xs text-secondary" title={page.saved}>
          {t("Saved as {path}", { path: page.saved })}
        </p>
      )}
      {page.answer && (
        <div className="flex flex-col gap-1">
          <h4 className="text-xs font-medium text-secondary">{t("Answer")}</h4>
          <pre className="max-h-60 overflow-auto rounded-control bg-surface-muted p-2 text-xs whitespace-pre-wrap">
            {page.answer}
          </pre>
        </div>
      )}
      {page.failed && (
        <p role="alert" className="text-xs text-danger">
          {page.failed}
        </p>
      )}
    </section>
  );
}
