// The card under an agent's call that started a session on a linked computer (HOST-11): "Watch" opens that session
// read only, with "Connect to interact" for a link with full access, as T3 Code's linked thread opens from its tool
// row. The transcript draws it for a call `linkedSessionOfCall` reads, as it draws a Page's card, and the module loads
// only once the owner opens the session.
import { Button } from "@rokartur/ui/button";
import { Suspense, lazy, useState } from "react";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import type { LinkedCall } from "./linked-hosts-call";

const Watch = lazy(async () => ({ default: (await import("./linked-hosts-watch")).WatchLinkedSession }));

export function LinkedSessionCard({ started }: { started: LinkedCall }) {
  const t = useTranslation();
  const [watching, setWatching] = useState(false);
  return (
    <section
      aria-label={t("Linked thread: {environment}", { environment: started.environment })}
      className="my-2 flex items-center gap-2 rounded-control border border-border px-3 py-2 text-sm"
    >
      <Icon name="hard-drive" className="text-secondary" />
      <span className="min-w-0 flex-1 truncate">
        {t("Started a thread on")} <span className="font-medium">{started.environment}</span>
      </span>
      <Button size="sm" variant="secondary" onClick={() => setWatching(true)}>
        {t("Watch")}
      </Button>
      {watching && (
        <Suspense fallback={null}>
          <Watch started={started} onClose={() => setWatching(false)} />
        </Suspense>
      )}
    </section>
  );
}
