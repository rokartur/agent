import { useState } from "react";
import { BrowserTab } from "./browser-tab";
import { IconButton } from "./icon";
import { useTranslation } from "./internationalization";

/** Keep the native view mounted while moving or expanding it. The agent's temporary page
 * address must never enter workspace history or be restored into a different session. */
export default function FloatingBrowser({
  session,
  url,
  covered,
  close,
}: {
  session: string;
  url: string;
  covered: boolean;
  close: () => void;
}) {
  const t = useTranslation();
  const [left, setLeft] = useState(false);
  const [expanded, setExpanded] = useState(false);
  return (
    <section
      aria-label={t("Floating browser preview")}
      hidden={covered}
      className="fixed bottom-4 z-20 flex flex-col overflow-hidden rounded-xl border border-border bg-background shadow-xl"
      style={{
        [left ? "left" : "right"]: 16,
        width: expanded ? "calc(100vw - 32px)" : "min(32rem, 100vw - 32px)",
        height: expanded ? "calc(100dvh - 80px)" : "min(28rem, 100dvh - 80px)",
        display: covered ? "none" : undefined,
      }}
    >
      <div className="flex items-center gap-1 border-b border-border px-2 py-1">
        <span className="flex-1 truncate text-xs text-secondary">{t("Floating browser preview")}</span>
        {!expanded && (
          <IconButton
            label={left ? t("Move preview right") : t("Move preview left")}
            icon={left ? "arrow-right" : "arrow-left"}
            onClick={() => setLeft(!left)}
          />
        )}
        <IconButton
          label={expanded ? t("Reduce preview") : t("Expand preview")}
          icon={expanded ? "minimize" : "maximize"}
          onClick={() => setExpanded(!expanded)}
        />
        <IconButton label={t("Close floating preview")} icon="close" onClick={close} />
      </div>
      <div className="min-h-0 flex-1">
        <BrowserTab session={session} covered={covered} initialLocation={url} />
      </div>
    </section>
  );
}
