import { Button } from "@rokartur/ui/button";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { answerForgeLink } from "./forge-ipc";
import { useTranslation } from "./internationalization";
import type { Row } from "./thread";
import { WorkRow } from "./work-row";

/** The agent's request to link a pull request or an issue to its session, drawn as T3 Code's LinkRequestCard, and one
 * line of the work log once it is answered. */
export function LinkRequestCard({ session, row }: { session: string; row: Extract<Row, { kind: "link_request" }> }) {
  const t = useTranslation();
  const client = useQueryClient();
  const decision = useMutation({
    mutationFn: (linked: boolean) => answerForgeLink(session, row.link, row.number, row.seq!, linked),
    onSuccess: () =>
      Promise.all(
        ["forge-links", "forge-item", "sessions", "sidebar"].map((key) =>
          client.invalidateQueries({ queryKey: [key] }),
        ),
      ),
  });
  const pull = row.link === "pr";
  const name = { number: row.number };
  if (row.answer !== null || decision.isSuccess) {
    const linked = row.answer ?? decision.variables;
    return (
      <WorkRow
        icon={linked ? "check" : "minus"}
        at={row.at}
        label={
          linked
            ? t(pull ? "Linked pull request #{number}" : "Linked issue #{number}", name)
            : t(pull ? "Dismissed the link to pull request #{number}" : "Dismissed the link to issue #{number}", name)
        }
      />
    );
  }
  const answerable = row.seq !== undefined && ["pr", "issue"].includes(row.link) && row.number > 0;
  const title = t(pull ? "Link pull request #{number} to this thread" : "Link issue #{number} to this thread", name);
  return (
    <div
      role="group"
      aria-label={title}
      className="flex min-w-0 flex-col gap-3 rounded-panel border border-border/60 bg-surface p-4"
    >
      <p className="text-sm font-medium text-foreground">{title}</p>
      {decision.isError && (
        <p role="alert" className="text-xs text-danger">
          {String(decision.error)}
        </p>
      )}
      {answerable ? (
        <div className="flex items-center justify-end gap-2">
          <Button
            size="sm"
            variant="ghost"
            className="min-h-6 px-2 text-xs"
            disabled={decision.isPending}
            onClick={() => decision.mutate(false)}
          >
            {t("Dismiss")}
          </Button>
          <Button
            size="sm"
            className="min-h-6 px-2 text-xs"
            disabled={decision.isPending}
            onClick={() => decision.mutate(true)}
          >
            {t("Link")}
          </Button>
        </div>
      ) : (
        <p className="text-xs text-muted">{t("Unavailable")}</p>
      )}
    </div>
  );
}
