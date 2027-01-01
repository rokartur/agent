import { useState } from "react";
import type { AgentBrowser } from "./agent-browsers";
import { BrowserTab } from "./browser-tab";
import { IconButton } from "./icon";
import { useTranslation } from "./internationalization";

/** Keep the native view mounted while moving or expanding it. The agent's temporary page
 * address must never enter workspace history or be restored into a different session. */
export default function FloatingBrowser({
  session,
  url,
  agent,
  agents,
  muted,
  onMutedChange,
  covered,
  openInPanel,
  close,
}: {
  session: string;
  url: string;
  /** The tab an agent works in; without one the preview opens `url` in a tab of its own. */
  agent?: AgentBrowser;
  agents: readonly AgentBrowser[];
  muted?: boolean;
  onMutedChange?: (muted: boolean) => void;
  covered: boolean;
  /** Shows the agent's tab in the panel instead, where it has a place already. */
  openInPanel?: () => void;
  close: () => void;
}) {
  const t = useTranslation();
  const [left, setLeft] = useState(false);
  const [expanded, setExpanded] = useState(false);
  return (
    <section
      aria-label={t("Floating browser preview")}
      hidden={covered}
      className="fixed bottom-4 z-20 flex flex-col overflow-hidden rounded-surface border border-border bg-background shadow-floating transition-opacity duration-(--duration-standard) starting:opacity-0"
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
        {openInPanel && <IconButton label={t("Open in right panel")} icon="panel-right" onClick={openInPanel} />}
        <IconButton label={t("Close floating preview")} icon="close" onClick={close} />
      </div>
      {/* The native page has square corners: 6 px in, they stay inside the round ones. */}
      <div className="min-h-0 flex-1 px-1.5 pb-1.5">
        {agent ? (
          <BrowserTab
            key={agent.tab}
            session={session}
            covered={covered}
            agent={agent}
            muted={muted}
            onMutedChange={onMutedChange}
          />
        ) : (
          <BrowserTab session={session} covered={covered} initialLocation={url} agents={agents} />
        )}
      </div>
    </section>
  );
}
