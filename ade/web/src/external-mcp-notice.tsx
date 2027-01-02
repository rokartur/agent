// A line for the window while an app's sign-in waits for the owner. It draws nothing when none does. It is apart
// from the wizard so the window can show it without loading the wizard.
import { Button } from "@rokartur/ui/button";
import { useExternalMcp } from "./external-mcp-ipc";
import { noticeLine } from "./external-mcp-model";
import { useTranslation } from "./internationalization";

/** `review` opens the approval page: on the one sign-in that waits, or on the list when several do. */
export function ExternalMcpNotice({ review }: { review: (request?: string) => void }) {
  const t = useTranslation();
  const waiting = useExternalMcp().data?.pending ?? [];
  const [first] = waiting;
  if (!first) return null;
  return (
    <div
      role="status"
      className="flex flex-wrap items-center gap-2 rounded-control border border-border px-3 py-2 text-sm"
    >
      <span className="min-w-0 flex-1 break-words">{noticeLine(waiting, t)}</span>
      <Button size="sm" variant="primary" onClick={() => review(waiting.length === 1 ? first.id : undefined)}>
        {t("Review|button")}
      </Button>
    </div>
  );
}
