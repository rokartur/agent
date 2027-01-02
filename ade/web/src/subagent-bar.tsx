import { Button } from "@rokartur/ui/button";
import { useEffect, useRef, useState } from "react";
import type { Row } from "./thread";
import { useTranslation } from "./internationalization";
import { MoreChevron } from "./work-row";

export function SubagentBar({
  session,
  rows,
  open,
  proactive,
}: {
  session: string;
  rows: readonly Row[];
  open: (session: string, call: string, automatic?: boolean) => void;
  proactive: boolean;
}) {
  const t = useTranslation();
  const [expanded, setExpanded] = useState(false);
  const seen = useRef(new Set<string>());
  const footer = rows.findLast((row) => row.kind === "footer");
  // The footer trails the streamed turn. Never pick up unfinished tools from an interrupted older turn.
  const agents =
    footer && !footer.ended
      ? rows
          .slice(footer.start)
          .filter((row) => row.kind === "subagent")
          .filter(({ call }) => call.status === "in_progress" || call.status === "pending")
      : [];
  useEffect(() => {
    let latest: string | undefined;
    for (const { call } of agents) {
      if (!seen.current.has(call.id)) latest = call.id;
      seen.current.add(call.id);
    }
    if (proactive && latest) open(session, latest, true);
  }, [agents, session, proactive, open]);
  if (!agents.length) return null;
  return (
    <section
      aria-label={t("Active subagents")}
      className="mx-auto flex max-h-32 w-full max-w-3xl shrink-0 flex-wrap items-center gap-2 overflow-auto px-4 py-1 text-xs"
    >
      <span className="text-secondary">
        {t("Active subagents")} · {agents.length}
      </span>
      {(expanded ? agents : agents.slice(0, 3)).map(({ call }) => (
        <button
          type="button"
          className="press h-6 max-w-48 truncate rounded-md bg-hover px-2 hover:bg-selected"
          key={call.id}
          onClick={() => open(session, call.id)}
        >
          {call.title || call.id}
        </button>
      ))}
      {agents.length > 3 && (
        <Button type="button" variant="ghost" size="xs" aria-expanded={expanded} onClick={() => setExpanded(!expanded)}>
          {expanded ? t("Show less") : t("Show more")}
          <MoreChevron open={expanded} />
        </Button>
      )}
    </section>
  );
}
