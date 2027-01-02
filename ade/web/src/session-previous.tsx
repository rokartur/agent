import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useMemo, useState } from "react";
import { forgetFreshSession, hasPreviousSession, previousRows, withPreviousSession } from "./fresh-session";
import { useTranslation } from "./internationalization";
import { previousHistory } from "./ipc";
import { SessionPrompts } from "./session-prompts";
import type { Row } from "./thread";

export function usePreviousSession(id: string, earlier: string | null | undefined, active: boolean, current: Row[]) {
  const t = useTranslation();
  const [shown, show] = useState(false);
  const previous = useQuery({
    queryKey: ["previous-history", id, earlier],
    queryFn: () => previousHistory(id),
    enabled: !!earlier && active,
    gcTime: 0,
    staleTime: Infinity,
    retry: false,
    refetchOnWindowFocus: false,
  });
  // Never reuse an unverified preview when the host recorded a durable boundary.
  useEffect(() => {
    if (earlier) forgetFreshSession(id);
  }, [id, earlier]);
  const before = useMemo(() => (earlier ? previousRows(previous.data) : null), [earlier, previous.data]);
  const visibleRows = useMemo(
    () => (before ? before.concat(current) : withPreviousSession(id, current)),
    [before, current, id],
  );
  const changes = previous.data?.changes;
  const controls =
    !active || !earlier ? null : previous.isError ? (
      <div role="alert" className="flex items-center justify-center gap-2 px-4 py-1 text-xs">
        {String(previous.error)}
        <Button size="sm" variant="ghost" onClick={() => void previous.refetch()}>
          {t("Retry")}
        </Button>
      </div>
    ) : previous.isPending ? (
      <p role="status" className="px-4 py-1 text-center text-xs text-secondary">
        {t("Loading earlier messages…")}
      </p>
    ) : (
      changes && (
        <div className="flex justify-center">
          <Button size="sm" variant="ghost" onClick={() => show(true)}>
            {t("View previous changes")}
          </Button>
          {shown && (
            <Dialog open onOpenChange={show}>
              <DialogPopup size="2xl">
                <DialogHeader
                  title={t("Previous changes")}
                  description={t("Read-only changes saved before the new conversation.")}
                />
                <DialogBody>
                  <div className="flex max-h-[72vh] flex-col gap-3">
                    {changes.truncated && (
                      <p role="status" className="text-sm">
                        {t("Some changes could not be displayed.")}
                      </p>
                    )}
                    <pre
                      tabIndex={0}
                      className="min-h-8 overflow-auto whitespace-pre font-mono text-xs leading-5 select-text"
                    >
                      {changes.text}
                    </pre>
                    <Button className="ms-auto" size="sm" onClick={() => show(false)}>
                      {t("Done")}
                    </Button>
                  </div>
                </DialogBody>
              </DialogPopup>
            </Dialog>
          )}
        </div>
      )
    );
  const [recall] = useState(() => new SessionPrompts());
  return {
    visibleRows,
    controls,
    hasPrevious: !!earlier || hasPreviousSession(id),
    promptHistory: () => recall.read(id, visibleRows),
  };
}
